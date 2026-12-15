// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Hesperus contributors

mod storage;

use std::collections::VecDeque;
use std::fmt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Color32, ColorImage, CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, TextureHandle,
    TextureOptions, Ui, pos2, vec2,
};
use hesperus_core::Framebuffer;
use hesperus_core::sd::SdCard;
use hesperus_s9::card_image::{self, Baseline};
use hesperus_s9::keep;
use hesperus_s9::private::CameraFiles;
use hesperus_s9::{
    Button, ClockTime, InputEvent, InputState, Machine, Monitor, RunState, ShutterStage, Status,
    private,
};

use self::storage::{PLAIN, Storage};
use crate::camera::{Camera, Pointer, Scene};
use crate::firmware::{self, LoadError, Request};
use crate::keymap::{self, Action, Keys};
use crate::panel::{self, LogEntry};

const LOG_LEN: usize = 30;
const BACKDROP: Color32 = Color32::from_rgb(0x10, 0x11, 0x12);
const ICON: Color32 = Color32::from_rgb(0x6c, 0x6e, 0x73);
const ICON_HOVER: Color32 = Color32::from_rgb(0xd2, 0xd3, 0xd6);
/// Margin around the camera drawing, in points.
const MARGIN: f32 = 16.0;
/// How fast the monitor moves to a preset, degrees per second.
const MONITOR_SPEED: f32 = 300.0;
/// Presets the M key steps through.
const PRESETS: [Monitor; 4] = [Monitor::OUT, Monitor::SIDE, Monitor::FRONT, Monitor::STOWED];
/// Instructions the emulator runs before it looks at its input queue again.
const SLICE: u64 = 50_000;
/// How long the emulator naps while there is nothing to run.
const IDLE: Duration = Duration::from_millis(8);
/// How often the emulator refreshes what the window draws.
const REFRESH: Duration = Duration::from_millis(33);
/// Serial output kept in memory.
const CONSOLE_BYTES: usize = 128 * 1024;
/// How long closing the window waits for the camera to turn off, seconds.
const CLOSE_WAIT: f64 = 20.0;
/// Lines of serial output drawn in the panel.
const CONSOLE_LINES: usize = 200;

/// Everything the window draws from. The emulation thread refreshes it a few
/// times a second, so the window never waits for the machine.
#[derive(Debug)]
struct Published {
    status: Status,
    lcd: Arc<Vec<u8>>,
    lcd_size: [usize; 2],
    console: String,
    /// The last lines of `console`, which is what the panel has room for.
    console_view: String,
    /// Bumped whenever the console changes, so the window knows to copy it.
    revision: u64,
    /// Why the camera's settings couldn't be saved, for the window to say.
    keep_error: Option<String>,
}

/// Where the installed camera keeps its flash chip and its controller's
/// memory between runs, and the chip's change count when it was last
/// saved.
#[derive(Debug)]
struct Keeper {
    files: CameraFiles,
    saved: u64,
}

impl Keeper {
    fn new(files: CameraFiles, machine: &Machine) -> Self {
        Self {
            files,
            saved: flash_changes(machine),
        }
    }

    /// Writes the controller's memory, and the chip if the firmware
    /// changed it since.
    fn keep(&mut self, machine: &Machine) -> Result<(), String> {
        let failed = |error| format!("The camera's settings couldn't be saved: {error}");
        keep::save_controller(&self.files.controller(), machine, host_clock()).map_err(failed)?;
        let Some(nand) = machine.flash() else {
            return Ok(());
        };
        let nand = nand.lock().map_err(|_| "the flash lock broke".to_owned())?;
        if nand.changes() == self.saved {
            return Ok(());
        }
        keep::save_flash(&self.files, &nand).map_err(failed)?;
        self.saved = nand.changes();
        Ok(())
    }
}

fn flash_changes(machine: &Machine) -> u64 {
    machine
        .flash()
        .and_then(|nand| nand.lock().ok().map(|nand| nand.changes()))
        .unwrap_or(0)
}

/// The emulator, running beside the window so a slow boot never freezes it.
/// It owns the machine outright: input arrives on a channel and everything
/// drawn comes from `published`.
#[derive(Debug)]
struct Emulation {
    events: Sender<InputEvent>,
    cards: Sender<CardJob>,
    published: Arc<Mutex<Published>>,
    stop: Arc<AtomicBool>,
    /// Hands back the card in the slot when the thread stops.
    handle: Option<JoinHandle<Option<HomeCard>>>,
    /// Whether the camera's settings are saved for the next run.
    keeps: bool,
}

/// A card in the camera and the folder it was built from.
#[derive(Debug)]
pub(crate) struct HomeCard {
    card: SdCard,
    folder: PathBuf,
    baseline: Baseline,
}

impl HomeCard {
    /// Copies what the camera wrote back to the folder. Returns why some
    /// of it couldn't be, if it couldn't.
    fn sync(&mut self) -> Result<(), String> {
        let synced = card_image::sync_to_folder(
            self.card.store_mut(),
            &self.folder,
            Some(&self.baseline),
        )
        .map_err(|error| format!("The camera's files can't be read off the card: {error}"))?;
        match synced.failed.as_slice() {
            [] => Ok(()),
            [first, rest @ ..] => Err(format!(
                "{} of the camera's files couldn't be copied to the card folder: {first}",
                rest.len() + 1
            )),
        }
    }
}

/// Card work for the emulation thread, which owns the slot.
#[derive(Debug)]
pub(crate) enum CardJob {
    /// Put this card in. Its files go back to the folder when it comes out.
    Insert(HomeCard),
    /// Take the card out and hand it back.
    Eject(Sender<Option<HomeCard>>),
}

impl Emulation {
    /// Starts the emulator on `machine`, with `card` already in the slot.
    /// With `home`, what the camera keeps goes there whenever it turns
    /// itself off and when the emulator stops.
    fn spawn(mut machine: Machine, card: Option<HomeCard>, home: Option<CameraFiles>) -> Self {
        let (cards, jobs) = channel();
        if let Some(card) = card {
            let _ = cards.send(CardJob::Insert(card));
        }
        let (events, inbox) = channel();
        let published = Arc::new(Mutex::new(Published {
            status: machine.status(),
            lcd: Arc::new(machine.lcd().as_bytes().to_vec()),
            lcd_size: [machine.lcd().width(), machine.lcd().height()],
            console: String::new(),
            console_view: String::new(),
            revision: 0,
            keep_error: None,
        }));
        let shared = Arc::clone(&published);
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let mut keeper = home.map(|files| Keeper::new(files, &machine));
        let keeps = keeper.is_some();
        let handle = thread::Builder::new()
            .name("hesperus-emulation".to_owned())
            .spawn(move || emulate(&mut machine, &inbox, &jobs, &shared, &flag, &mut keeper))
            .expect("emulation thread");
        Self {
            events,
            cards,
            published,
            stop,
            handle: Some(handle),
            keeps,
        }
    }

    /// Stops the emulator and takes the card out. Also says why the
    /// camera's settings couldn't be saved, if they couldn't.
    fn finish(mut self) -> (Option<HomeCard>, Option<String>) {
        self.stop.store(true, Ordering::Relaxed);
        let card = self
            .handle
            .take()
            .and_then(|handle| handle.join().ok().flatten());
        let error = self
            .published
            .lock()
            .ok()
            .and_then(|mut out| out.keep_error.take());
        (card, error)
    }
}

impl Drop for Emulation {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Closing the window still gets the camera's files home.
        if let Some(handle) = self.handle.take()
            && let Ok(Some(mut card)) = handle.join()
        {
            let _ = card.sync();
        }
    }
}

fn emulate(
    machine: &mut Machine,
    inbox: &Receiver<InputEvent>,
    jobs: &Receiver<CardJob>,
    published: &Arc<Mutex<Published>>,
    stop: &AtomicBool,
    keeper: &mut Option<Keeper>,
) -> Option<HomeCard> {
    let mut refreshed = Instant::now();
    let mut home = None;
    while !stop.load(Ordering::Relaxed) {
        take_card_jobs(machine, jobs, &mut home);
        for event in inbox.try_iter() {
            if matches!(event, InputEvent::Power(true)) {
                let mut out = published.lock().expect("published");
                out.console.clear();
                out.console_view.clear();
                out.revision += 1;
            }
            machine.send(event);
        }
        let was_on = machine.powered();
        // Running, not the lever: after OFF the camera turns itself off.
        if was_on && matches!(machine.run_state(), RunState::Running) {
            let _ = machine.run_slice(SLICE);
        } else {
            thread::sleep(IDLE);
        }
        if was_on && !machine.powered() {
            keep(machine, keeper, published);
        }
        if refreshed.elapsed() >= REFRESH {
            refresh(machine, published);
            refreshed = Instant::now();
        }
    }
    keep(machine, keeper, published);
    take_card(machine, &mut home)
}

fn keep(machine: &Machine, keeper: &mut Option<Keeper>, published: &Mutex<Published>) {
    let Some(keeper) = keeper else {
        return;
    };
    if let Err(error) = keeper.keep(machine)
        && let Ok(mut out) = published.lock()
    {
        out.keep_error = Some(error);
    }
}

/// Takes the card out of the slot, with where it came from.
fn take_card(machine: &mut Machine, home: &mut Option<(PathBuf, Baseline)>) -> Option<HomeCard> {
    let card = machine.eject_card()?;
    let (folder, baseline) = home.take()?;
    Some(HomeCard {
        card,
        folder,
        baseline,
    })
}

fn take_card_jobs(
    machine: &mut Machine,
    jobs: &Receiver<CardJob>,
    home: &mut Option<(PathBuf, Baseline)>,
) {
    for job in jobs.try_iter() {
        match job {
            CardJob::Insert(new) => {
                // Only one card fits, so one still in goes home first.
                if let Some(mut old) = take_card(machine, home) {
                    let _ = old.sync();
                }
                machine.insert_card(new.card);
                *home = Some((new.folder, new.baseline));
            }
            CardJob::Eject(reply) => {
                let _ = reply.send(take_card(machine, home));
            }
        }
    }
}

fn refresh(machine: &mut Machine, published: &Arc<Mutex<Published>>) {
    let bytes = machine.console().lock().expect("console").take();
    let status = machine.status();
    if !machine.cores_empty() {
        machine.scan_out();
    }
    let lcd = Arc::new(machine.lcd().as_bytes().to_vec());
    let mut out = published.lock().expect("published");
    if !bytes.is_empty() {
        out.console.push_str(&String::from_utf8_lossy(&bytes));
        trim(&mut out.console);
        out.console_view = tail(&out.console);
        out.revision += 1;
    }
    out.status = status;
    out.lcd = lcd;
}

/// Drops the oldest output once the buffer is full, cutting at a line end.
fn trim(text: &mut String) {
    if text.len() <= CONSOLE_BYTES {
        return;
    }
    let mut cut = text.len() - CONSOLE_BYTES;
    while !text.is_char_boundary(cut) {
        cut += 1;
    }
    cut = text[cut..].find('\n').map_or(cut, |at| cut + at + 1);
    text.drain(..cut);
}

fn tail(text: &str) -> String {
    text.lines()
        .rev()
        .take(CONSOLE_LINES)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("\n")
}

/// Who drives the machine.
#[derive(Debug)]
enum Core {
    /// No firmware: the window steps the machine itself.
    Idle(Box<Machine>),
    /// Firmware: the emulation thread owns the machine.
    Running(Emulation),
}

pub struct HesperusApp {
    core: Core,
    /// Mirror of the machine's input, so the body is drawn without waiting
    /// for the emulation thread.
    input: InputState,
    console: String,
    console_view: String,
    console_bottom: f32,
    revision: u64,
    firmware: Option<String>,
    firmware_error: Option<String>,
    /// Firmware installs and the SD card.
    storage: Storage,
    screen: TextureHandle,
    camera: Camera,
    log: VecDeque<LogEntry>,
    /// Unwrapped mode dial position, so the dial keeps turning the same way
    /// past C3 instead of jumping back to iA.
    mode_steps: i64,
    shutter_pulse: VecDeque<ShutterStage>,
    panel_open: bool,
    /// Preset the monitor is moving to.
    monitor_goal: Option<Monitor>,
    last_time: Option<f64>,
    /// When the window was asked to close while the camera was on.
    closing: Option<f64>,
}

impl fmt::Debug for HesperusApp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HesperusApp")
            .field("input", &self.input)
            .field("camera", &self.camera)
            .field("log", &self.log.len())
            .field("mode_steps", &self.mode_steps)
            .field("monitor_goal", &self.monitor_goal)
            .field("firmware", &self.firmware)
            .field("firmware_error", &self.firmware_error)
            .field("emulating", &matches!(self.core, Core::Running(_)))
            .finish_non_exhaustive()
    }
}

impl HesperusApp {
    pub fn new(cc: &eframe::CreationContext<'_>, request: &Request) -> Self {
        let root = private_dir();
        let mut app = Self::with_camera(&cc.egui_ctx, Camera::new(root.clone()));
        app.storage = Storage::new(root);
        app.storage.cmdline.clone_from(&request.cmdline);
        app.boot(request);
        app
    }

    fn with_camera(ctx: &egui::Context, camera: Camera) -> Self {
        ctx.set_theme(egui::Theme::Dark);
        let machine = Machine::default();
        let screen = ctx.load_texture(
            "hesperus-lcd",
            lcd_image(machine.lcd()),
            TextureOptions::LINEAR,
        );
        let input = machine.input().clone();
        let mode_steps = input.mode_dial.index() as i64;
        Self {
            core: Core::Idle(Box::new(machine)),
            input,
            console: String::new(),
            console_view: String::new(),
            console_bottom: 0.0,
            revision: 0,
            firmware: None,
            firmware_error: None,
            storage: Storage::default(),
            screen,
            camera,
            log: VecDeque::with_capacity(LOG_LEN),
            mode_steps,
            shutter_pulse: VecDeque::new(),
            panel_open: true,
            monitor_goal: None,
            last_time: None,
            closing: None,
        }
    }

    /// Loads the firmware, hands the machine to the emulation thread and
    /// powers the camera on. A failure leaves the machine on its test screen
    /// and says why in the panel; no firmware at all brings up the install
    /// card instead.
    fn boot(&mut self, request: &Request) {
        if !matches!(self.core, Core::Idle(_)) {
            return;
        }
        // Booting starts from power off, so the lever shows the camera
        // coming on.
        if self.input.power {
            self.send(InputEvent::Power(false), 0.0);
        }
        let Core::Idle(mut machine) = std::mem::replace(&mut self.core, Core::Idle(Box::default()))
        else {
            return;
        };
        match firmware::load(&mut machine, request, self.storage.root.as_deref()) {
            Ok(loaded) => {
                self.firmware = Some(loaded.describe());
                self.storage.installed = loaded.installed.is_some();
                machine.set_clock(host_clock());
                let card = self.storage.card_for_boot();
                // The installed camera keeps its settings between runs. A
                // dump booted from elsewhere is left as it is.
                let home = self
                    .storage
                    .files()
                    .filter(|files| files.flash() == loaded.path);
                if let Some(files) = &home {
                    keep::load_controller(&files.controller(), &mut machine, host_clock());
                }
                // Levels measured on a real body, whichever flash boots.
                if let Some(readings) = self.storage.files().and_then(|files| {
                    hesperus_s9::readings::load(&files.readings())
                        .ok()
                        .flatten()
                }) {
                    machine.apply_readings(&readings);
                }
                self.core = Core::Running(Emulation::spawn(*machine, card, home));
                self.send(InputEvent::Power(true), 0.0);
            }
            Err(LoadError::Missing) => self.core = Core::Idle(machine),
            Err(error) => {
                self.core = Core::Idle(machine);
                self.firmware_error = Some(error.to_string());
                // An install that doesn't start can still be removed.
                self.storage.installed = self
                    .storage
                    .files()
                    .is_some_and(|files| files.flash().is_file());
            }
        }
    }

    fn status(&self) -> Status {
        match &self.core {
            Core::Idle(machine) => machine.status(),
            Core::Running(emu) => emu.published.lock().expect("published").status.clone(),
        }
    }

    fn send(&mut self, event: InputEvent, now: f64) {
        if !self.input.apply(event) {
            return;
        }
        if matches!(event, InputEvent::Power(true)) {
            self.console.clear();
            self.console_view.clear();
        }
        match &mut self.core {
            Core::Idle(machine) => machine.send(event),
            Core::Running(emu) => {
                let _ = emu.events.send(event);
            }
        }
        let entry = LogEntry {
            frame: self.status().frames,
            time: now,
            event,
        };
        if let Some(last) = self.log.front_mut()
            && matches!(
                (last.event, event),
                (InputEvent::Touch { .. }, InputEvent::Touch { .. })
                    | (InputEvent::Monitor(_), InputEvent::Monitor(_))
            )
        {
            *last = entry;
            return;
        }
        self.log.push_front(entry);
        self.log.truncate(LOG_LEN);
    }

    fn tap(&mut self, action: Action, now: f64) {
        let event = match action {
            Action::Rotate(dial, detents) => InputEvent::Rotate { dial, detents },
            Action::Mode(steps) => {
                self.mode_steps += i64::from(steps);
                InputEvent::ModeDial(self.input.mode_dial.turned(steps))
            }
            Action::Power => InputEvent::Power(!self.input.power),
            Action::Monitor => {
                self.monitor_goal = Some(next_preset(self.input.monitor));
                return;
            }
            Action::Hold(_) | Action::Shutter(_) => return,
        };
        self.send(event, now);
    }

    /// Merges mouse and keyboard into one wanted state and sends the machine
    /// only what differs, so both inputs animate the same controls.
    fn sync(&mut self, keys: &Keys, pointer: &Pointer, now: f64) {
        for &action in keys.taps.iter().chain(&pointer.taps) {
            self.tap(action, now);
        }
        for button in Button::ALL {
            let want = pointer.held.contains(&button) || keys.holds(button);
            if want != self.input.is_pressed(button) {
                let event = if want {
                    InputEvent::Press(button)
                } else {
                    InputEvent::Release(button)
                };
                self.send(event, now);
            }
        }

        // A quick click is over within one GUI frame, so play it back as
        // half, full, release on consecutive frames.
        if pointer.shutter_click {
            if self.input.shutter < ShutterStage::Half {
                self.shutter_pulse.push_back(ShutterStage::Half);
            }
            self.shutter_pulse.push_back(ShutterStage::Full);
        }
        let forced = self.shutter_pulse.pop_front().unwrap_or_default();
        let stage = pointer.shutter.max(keys.shutter()).max(forced);
        if stage != self.input.shutter {
            self.send(InputEvent::Shutter(stage), now);
        }

        if pointer.touch != self.input.touch {
            let event = match pointer.touch {
                Some((x, y)) => InputEvent::Touch { x, y },
                None => InputEvent::TouchRelease,
            };
            self.send(event, now);
        }

        if pointer.flip {
            let m = self.input.monitor;
            self.monitor_goal = Some(if m.swing() < Monitor::CLEARANCE {
                Monitor::SIDE
            } else {
                Monitor::OUT
            });
        }
        if let Some(pose) = pointer.monitor {
            self.monitor_goal = None;
            if pose != self.input.monitor {
                self.send(InputEvent::Monitor(pose), now);
            }
        }
    }

    /// Moves the monitor a step toward its preset along a path the hinges
    /// allow: out past 90° first whenever the turn has to change.
    fn advance_monitor(&mut self, dt: f32, now: f64) {
        let Some(goal) = self.monitor_goal else {
            return;
        };
        let m = self.input.monitor;
        let turned = (m.turn() - goal.turn()).abs() < 0.5;
        let swing_to = if turned {
            goal.swing()
        } else {
            goal.swing().max(Monitor::CLEARANCE + 2.0)
        };
        let max = MONITOR_SPEED * dt;
        let toward = |from: f32, to: f32| from + (to - from).clamp(-max, max);
        let mut next = m.moved_toward(toward(m.swing(), swing_to), toward(m.turn(), goal.turn()));
        let arrived =
            (next.swing() - goal.swing()).abs() < 0.5 && (next.turn() - goal.turn()).abs() < 0.5;
        if arrived {
            next = goal;
            self.monitor_goal = None;
        } else if next == m {
            self.monitor_goal = None;
        }
        if next != m {
            self.send(InputEvent::Monitor(next), now);
        }
    }

    fn camera(&mut self, ui: &mut Ui, keys: &Keys, now: f64) {
        let area = ui.max_rect();
        let dt = self.last_time.map_or(0.0, |t| (now - t) as f32).min(0.1);
        self.last_time = Some(now);
        let screen = self.screen.id();
        let input = self.input.clone();
        let run_state = self.status().run_state;
        let mut pointer = self.camera.ui(
            ui,
            area.shrink(MARGIN),
            &Scene {
                input: &input,
                run_state: &run_state,
                lcd: screen,
                mode_steps: self.mode_steps,
            },
        );
        // The install card covers the camera, so neither the mouse nor the
        // keyboard reaches it.
        let covered = self.setup_visible();
        let no_keys = Keys::default();
        if covered {
            pointer = Pointer::default();
        }
        // After the camera, so these sit on top of the camera's drag area.
        self.draw_storage(ui, area, now);
        self.panel_toggle(ui, area);
        self.sync(if covered { &no_keys } else { keys }, &pointer, now);
        self.advance_monitor(dt, now);
        let image = match &mut self.core {
            Core::Idle(machine) => {
                let _ = machine.run_frame();
                lcd_image(machine.lcd())
            }
            Core::Running(emu) => {
                let out = emu.published.lock().expect("published");
                ColorImage::from_rgba_unmultiplied(out.lcd_size, &out.lcd[..])
            }
        };
        self.screen.set(image, TextureOptions::LINEAR);
    }

    /// Closing the window turns a camera that keeps its settings off
    /// first, the way the lever does, because the firmware stores them as
    /// it shuts down. The window closes once it's off, after `CLOSE_WAIT`,
    /// or straight away on a second close. Turning it back on stays open.
    fn tend_close(&mut self, ctx: &egui::Context, requested: bool, now: f64) {
        let keeps = matches!(&self.core, Core::Running(emu) if emu.keeps);
        let on = keeps && self.status().powered;
        match self.closing {
            None if requested && on => {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.closing = Some(now);
                if self.input.power {
                    self.send(InputEvent::Power(false), now);
                }
                self.storage.say(
                    "Turning the camera off so it keeps its settings. Close again to quit now.",
                    PLAIN,
                    now,
                );
            }
            Some(_) if self.input.power => self.closing = None,
            Some(since) if !on || now - since >= CLOSE_WAIT => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            _ => {}
        }
    }

    /// Copies the firmware's serial output across when the emulator has more
    /// of it than the panel last saw.
    fn sync_console(&mut self) {
        let Core::Running(emu) = &self.core else {
            return;
        };
        let out = emu.published.lock().expect("published");
        if out.revision == self.revision {
            return;
        }
        self.revision = out.revision;
        self.console.clone_from(&out.console);
        self.console_view.clone_from(&out.console_view);
    }

    fn panel_toggle(&mut self, ui: &Ui, area: Rect) {
        let rect = Rect::from_min_size(
            pos2(area.right() - 36.0, area.top() + 10.0),
            vec2(26.0, 20.0),
        );
        let id = Id::unique("hesperus-panel-toggle");
        let tip = if self.panel_open {
            "Hide machine panel"
        } else {
            "Show machine panel"
        };
        let response = ui
            .interact(rect, id, Sense::CLICK)
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(tip);
        if response.clicked() {
            self.panel_open = !self.panel_open;
        }
        let open = ui.animate_bool_with_time(id, self.panel_open, 0.15);
        let color = if response.hovered() { ICON_HOVER } else { ICON };
        let painter = ui.painter();
        painter.rect_stroke(rect, 4.0, Stroke::new(1.5, color), StrokeKind::Inside);
        let side = Rect::from_min_max(pos2(rect.right() - 10.0, rect.top()), rect.max);
        painter.line_segment(
            [side.left_top(), side.left_bottom()],
            Stroke::new(1.5, color),
        );
        painter.rect_filled(side.shrink(3.0), 1.0, color.gamma_multiply(open));
    }
}

impl eframe::App for HesperusApp {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        self.frame(ui, Some(frame));
    }
}

impl HesperusApp {
    /// One frame. `parent` is the window, for dialogs to sit over; tests
    /// have none.
    fn frame(&mut self, ui: &mut Ui, parent: Option<&eframe::Frame>) {
        let keys = ui.input(keymap::read);
        let now = ui.input(|i| i.time);
        let dropped: Vec<PathBuf> = ui.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_owned())
                .collect()
        });
        if !dropped.is_empty() {
            self.take_files(dropped, now);
        }
        self.tend_storage(parent, now);
        let close = ui.input(|i| i.viewport().close_requested());
        self.tend_close(ui.ctx(), close, now);
        self.sync_console();
        let status = self.status();
        let mut open = self.panel_open;
        let note = self.camera.skin_note().map(str::to_owned);
        let install_shown = self.setup_visible();
        let running = matches!(self.core, Core::Running(_));
        let asks = egui::Panel::right("hesperus-machine-panel")
            .resizable(true)
            .default_size(320.0)
            .size_range(240.0..=560.0)
            .show_collapsible(ui, &mut open, |ui| {
                panel::show(
                    ui,
                    panel::View {
                        status: &status,
                        input: &self.input,
                        log: &self.log,
                        now,
                        photos: note.as_deref(),
                        console: &mut self.console_view,
                        console_bottom: &mut self.console_bottom,
                        firmware: self.firmware.as_deref(),
                        firmware_error: self.firmware_error.as_deref(),
                        installed: self.storage.installed,
                        install_shown,
                        confirm_remove: self.storage.confirm_remove,
                        // The card is for updating firmware that's already
                        // in; before that, the install card is the way in.
                        card: if running {
                            self.storage.card_view(status.card)
                        } else {
                            None
                        },
                    },
                )
            });
        if let Some(asks) = asks.map(|shown| shown.inner) {
            self.storage.asks.extend(asks);
        }
        self.panel_open = open;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BACKDROP))
            .show(ui, |ui| self.camera(ui, &keys, now));
        ui.request_repaint();
    }
}

/// `HESPERUS_PRIVATE`, else the `private/` folder of the checkout we run in,
/// else the per-user data folder, so an installed build has somewhere to put
/// the firmware it installs.
fn private_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("HESPERUS_PRIVATE") {
        return Some(PathBuf::from(dir));
    }
    std::env::current_dir()
        .ok()
        .and_then(|cwd| private::find_root(&cwd))
        .or_else(private::user_root)
}

/// The host's local time, for the camera's clock to start from.
fn host_clock() -> ClockTime {
    let now = jiff::ZonedDateTime::now();
    ClockTime {
        year: now.year().max(2000) as u16,
        month: now.month() as u8,
        day: now.day() as u8,
        hour: now.hour() as u8,
        minute: now.minute() as u8,
        second: now.second() as u8,
    }
}

/// The preset after the one the monitor is closest to.
fn next_preset(m: Monitor) -> Monitor {
    let distance = |p: &Monitor| (p.swing() - m.swing()).abs() + (p.turn() - m.turn()).abs();
    let nearest = (0..PRESETS.len())
        .min_by(|a, b| distance(&PRESETS[*a]).total_cmp(&distance(&PRESETS[*b])))
        .unwrap_or(0);
    PRESETS[(nearest + 1) % PRESETS.len()]
}

fn lcd_image(lcd: &Framebuffer) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([lcd.width(), lcd.height()], lcd.as_bytes())
}

#[cfg(test)]
mod tests {
    use eframe::egui::{
        Context, Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2,
        RawInput, TouchPhase, Vec2,
    };
    use hesperus_s9::{Dial, ModeDial};

    use super::*;
    use crate::camera::Control;

    const SCREEN: Rect = Rect::from_min_max(Pos2::ZERO, pos2(1280.0, 860.0));

    struct Rig {
        ctx: Context,
        app: HesperusApp,
        frame: u32,
    }

    impl Rig {
        fn new() -> Self {
            let ctx = Context::default();
            let mut app = HesperusApp::with_camera(&ctx, Camera::plain());
            app.panel_open = false;
            app.storage.setup.dismissed = true;
            let mut rig = Self { ctx, app, frame: 0 };
            rig.step(vec![]);
            rig
        }

        fn step(&mut self, events: Vec<Event>) {
            self.frame += 1;
            let input = RawInput {
                screen_rect: Some(SCREEN),
                time: Some(f64::from(self.frame) / 60.0),
                events,
                ..Default::default()
            };
            let app = &mut self.app;
            let mut output = self.ctx.run_ui(input, |ui| app.frame(ui, None));
            output.textures_delta.clear();
        }

        fn layout(&self) -> crate::camera::space::Layout {
            Camera::layout(SCREEN.shrink(MARGIN))
        }

        fn at(&self, control: Control) -> Pos2 {
            Camera::locate(&self.layout(), control, self.input().monitor)
        }

        fn key(&mut self, key: Key, pressed: bool) {
            self.step(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }

        fn mouse(&mut self, pos: Pos2, pressed: bool) {
            self.step(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }

        fn drag(&mut self, from: Pos2, to: Pos2, steps: u32) {
            self.step(vec![Event::PointerMoved(from)]);
            self.mouse(from, true);
            for k in 1..=steps {
                let p = from + (to - from) * (k as f32 / steps as f32);
                self.step(vec![Event::PointerMoved(p)]);
            }
            self.mouse(to, false);
        }

        fn input(&self) -> &InputState {
            &self.app.input
        }

        fn shutter_log(&self) -> Vec<ShutterStage> {
            let mut stages: Vec<_> = (self.app.log.iter())
                .filter_map(|e| match e.event {
                    InputEvent::Shutter(stage) => Some(stage),
                    _ => None,
                })
                .collect();
            stages.reverse();
            stages
        }
    }

    #[test]
    fn keyboard_drives_the_controls() {
        let mut rig = Rig::new();
        rig.key(Key::O, true);
        rig.key(Key::O, false);
        assert!(rig.input().power);
        rig.key(Key::L, true);
        assert!(rig.input().is_pressed(Button::Lut));
        rig.key(Key::L, false);
        assert!(!rig.input().is_pressed(Button::Lut));
        rig.key(Key::F, true);
        assert_eq!(rig.input().shutter, ShutterStage::Half);
        rig.key(Key::Space, true);
        assert_eq!(rig.input().shutter, ShutterStage::Full);
        rig.key(Key::Space, false);
        rig.key(Key::F, false);
        assert_eq!(rig.input().shutter, ShutterStage::Released);
        rig.key(Key::CloseBracket, true);
        rig.key(Key::CloseBracket, false);
        rig.key(Key::Comma, true);
        assert_eq!((rig.input().control_dial, rig.input().front_dial), (1, -1));
        rig.key(Key::PageUp, true);
        assert_eq!(rig.input().mode_dial, ModeDial::Custom3);
        assert_eq!(rig.app.mode_steps, -1);
    }

    #[test]
    fn mouse_presses_and_releases_buttons() {
        let mut rig = Rig::new();
        let q = rig.at(Control::Button(Button::QuickMenu));
        rig.step(vec![Event::PointerMoved(q)]);
        rig.mouse(q, true);
        assert!(rig.input().is_pressed(Button::QuickMenu));
        rig.step(vec![Event::PointerMoved(q + vec2(0.0, 200.0))]);
        assert!(
            !rig.input().is_pressed(Button::QuickMenu),
            "leaving releases"
        );
        rig.mouse(q, false);
        rig.step(vec![]);
        assert_eq!(rig.input().pressed().count(), 0);
    }

    #[test]
    fn every_button_on_the_body_can_be_pressed() {
        for button in Button::ALL {
            let mut rig = Rig::new();
            let at = rig.at(Control::Button(button));
            rig.step(vec![Event::PointerMoved(at)]);
            rig.mouse(at, true);
            assert!(rig.input().is_pressed(button), "{button:?} at {at:?}");
        }
    }

    #[test]
    fn quick_shutter_click_is_a_full_press() {
        let mut rig = Rig::new();
        let shutter = rig.at(Control::Shutter);
        rig.step(vec![Event::PointerMoved(shutter)]);
        rig.mouse(shutter, true);
        rig.mouse(shutter, false);
        rig.step(vec![]);
        rig.step(vec![]);
        assert_eq!(
            rig.shutter_log(),
            [
                ShutterStage::Half,
                ShutterStage::Full,
                ShutterStage::Released
            ]
        );
    }

    #[test]
    fn dragging_the_shutter_down_is_a_full_press() {
        let mut rig = Rig::new();
        let shutter = rig.at(Control::Shutter);
        rig.step(vec![Event::PointerMoved(shutter)]);
        rig.mouse(shutter, true);
        assert_eq!(rig.input().shutter, ShutterStage::Half);
        rig.step(vec![Event::PointerMoved(shutter + vec2(0.0, 12.0))]);
        assert_eq!(rig.input().shutter, ShutterStage::Full);
        rig.mouse(shutter + vec2(0.0, 12.0), false);
        rig.step(vec![]);
        assert_eq!(rig.input().shutter, ShutterStage::Released);
    }

    #[test]
    fn touch_maps_to_lcd_pixels() {
        let mut rig = Rig::new();
        let lcd = rig.at(Control::Lcd);
        rig.step(vec![Event::PointerMoved(lcd)]);
        rig.mouse(lcd, true);
        let (x, y) = rig.input().touch.expect("touching");
        assert!(x.abs_diff(480) <= 2 && y.abs_diff(320) <= 2, "{x},{y}");
        rig.mouse(lcd, false);
        assert_eq!(rig.input().touch, None);
    }

    #[test]
    fn wheel_turns_the_dial_under_the_pointer() {
        let mut rig = Rig::new();
        let dial = rig.at(Control::Dial(Dial::Control));
        let notch = |y: f32| Event::MouseWheel {
            unit: MouseWheelUnit::Line,
            delta: vec2(0.0, y),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        };
        rig.step(vec![Event::PointerMoved(dial), notch(1.0)]);
        rig.step(vec![notch(1.0)]);
        rig.step(vec![notch(-1.0)]);
        assert_eq!((rig.input().control_dial, rig.input().front_dial), (1, 0));
    }

    #[test]
    fn dragging_around_the_ring_counts_detents() {
        let mut rig = Rig::new();
        let layout = rig.layout();
        let spot = crate::camera::locate_ring(&layout, Dial::Control);
        let on_ring = |deg: f32| spot.0 + Vec2::angled((deg - 90.0).to_radians()) * spot.1;
        rig.step(vec![Event::PointerMoved(on_ring(0.0))]);
        rig.mouse(on_ring(0.0), true);
        for deg in (5..=95).step_by(5) {
            rig.step(vec![Event::PointerMoved(on_ring(deg as f32))]);
        }
        rig.mouse(on_ring(95.0), false);
        assert_eq!(rig.input().control_dial, 6);
    }

    #[test]
    fn clicking_a_dial_does_not_turn_it() {
        let mut rig = Rig::new();
        let layout = rig.layout();
        let spot = crate::camera::locate_ring(&layout, Dial::Control);
        let on_ring = |deg: f32| spot.0 + Vec2::angled((deg - 90.0).to_radians()) * spot.1;
        rig.drag(on_ring(0.0), on_ring(60.0), 12);
        let turned = rig.input().control_dial;
        // A press far round the ring must not count the gap since the
        // last drag.
        for deg in [200.0, 300.0] {
            rig.step(vec![Event::PointerMoved(on_ring(deg))]);
            rig.mouse(on_ring(deg), true);
            rig.mouse(on_ring(deg), false);
        }
        assert_eq!(rig.input().control_dial, turned);
        let mode = rig.input().mode_dial;
        let (disc, r) = crate::camera::locate_mode_disc(&layout);
        let label = disc + vec2(r * 0.6, 0.0);
        rig.step(vec![Event::PointerMoved(label)]);
        rig.mouse(label, true);
        rig.mouse(label, false);
        assert_eq!(rig.input().mode_dial, mode);
    }

    #[test]
    fn the_mode_dial_turns_the_way_it_is_dragged() {
        let mut rig = Rig::new();
        let (disc, r) = crate::camera::locate_mode_disc(&rig.layout());
        let at = |deg: f32| disc + Vec2::angled(deg.to_radians()) * r * 0.7;
        let before = rig.app.mode_steps;
        rig.step(vec![Event::PointerMoved(at(180.0))]);
        rig.mouse(at(180.0), true);
        for deg in (185..=260).step_by(5) {
            rig.step(vec![Event::PointerMoved(at(deg as f32))]);
        }
        rig.mouse(at(260.0), false);
        // 80° clockwise is two detents, and the drawn dial follows.
        let turned = crate::camera::mode_dial_angle(rig.app.mode_steps)
            - crate::camera::mode_dial_angle(before);
        assert_eq!(turned, 72.0, "{} -> {}", before, rig.app.mode_steps);
    }

    #[test]
    fn the_panel_toggle_wins_over_the_camera() {
        let mut rig = Rig::new();
        assert!(!rig.app.panel_open);
        let corner = pos2(SCREEN.right() - 20.0, SCREEN.top() + 24.0);
        rig.step(vec![Event::PointerMoved(corner)]);
        rig.mouse(corner, true);
        rig.mouse(corner, false);
        rig.step(vec![]);
        assert!(rig.app.panel_open);
    }

    #[test]
    fn clicking_the_power_lever_toggles_power() {
        let mut rig = Rig::new();
        let lever = rig.at(Control::Power);
        rig.step(vec![Event::PointerMoved(lever)]);
        rig.mouse(lever, true);
        rig.mouse(lever, false);
        assert!(rig.input().power);
        assert!(matches!(rig.app.log.front(), Some(e) if e.event == InputEvent::Power(true)));
    }

    #[test]
    fn a_missing_firmware_image_is_reported_and_leaves_the_camera_off() {
        let ctx = Context::default();
        let mut app = HesperusApp::with_camera(&ctx, Camera::plain());
        app.boot(&Request {
            flash: Some(PathBuf::from("/nonexistent/flash.bin")),
            ..Request::default()
        });
        assert!(app.firmware_error.is_some());
        assert!(app.firmware.is_none());
        assert!(
            matches!(app.core, Core::Idle(_)),
            "nothing to emulate without an image"
        );
        assert!(!app.input.power);
    }

    #[test]
    fn powering_on_starts_the_console_from_scratch() {
        let mut rig = Rig::new();
        rig.app.console = "stale".to_owned();
        rig.app.console_view = "stale".to_owned();
        rig.key(Key::O, true);
        rig.key(Key::O, false);
        assert!(rig.input().power);
        assert!(rig.app.console.is_empty());
    }

    mod storage {
        use std::path::Path;
        use std::sync::Arc;

        use eframe::egui::DroppedFile;
        use hesperus_firmware::upd::{Builder, TYPE_ENCRYPTED, TYPE_VERBATIM};
        use hesperus_s9::install;

        use super::*;
        use crate::setup::Stage;

        /// Made up for these tests. Not from any camera.
        const KEY: [u8; 16] = *b"hesperus-gui-key";

        #[derive(Debug)]
        struct Dropped(PathBuf);

        impl DroppedFile for Dropped {
            fn path(&self) -> &Path {
                &self.0
            }

            fn bytes(&self) -> Result<Vec<u8>, String> {
                std::fs::read(&self.0).map_err(|error| error.to_string())
            }
        }

        fn s9_update(kind: u32) -> Vec<u8> {
            Builder::new(hesperus_s9::spec::PLATFORM_CODE)
                .key(KEY)
                .partition_at("program", kind, 0x80000, vec![0x22; 4096])
                .build()
        }

        fn zipped(name: &str, data: &[u8]) -> Vec<u8> {
            use std::io::Write;
            let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            writer
                .start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(data).unwrap();
            writer.finish().unwrap().into_inner()
        }

        fn rig(root: &Path) -> Rig {
            let ctx = Context::default();
            let mut app = HesperusApp::with_camera(&ctx, Camera::plain());
            app.storage = Storage::new(Some(root.to_owned()));
            let mut rig = Rig { ctx, app, frame: 0 };
            rig.step(vec![]);
            rig
        }

        impl Rig {
            fn drop_files(&mut self, paths: &[PathBuf]) {
                self.frame += 1;
                let input = RawInput {
                    screen_rect: Some(SCREEN),
                    time: Some(f64::from(self.frame) / 60.0),
                    dropped_files: paths
                        .iter()
                        .map(|p| Arc::new(Dropped(p.clone())) as _)
                        .collect(),
                    ..Default::default()
                };
                let app = &mut self.app;
                let mut output = self.ctx.run_ui(input, |ui| app.frame(ui, None));
                output.textures_delta.clear();
            }

            /// One frame, with the window's close button pressed if
            /// `close`. Time stands still unless `tick`. Returns what the
            /// app told the window.
            fn window(&mut self, close: bool, tick: bool) -> Vec<egui::ViewportCommand> {
                if tick {
                    self.frame += 1;
                }
                let mut input = RawInput {
                    screen_rect: Some(SCREEN),
                    time: Some(f64::from(self.frame) / 60.0),
                    ..Default::default()
                };
                if close {
                    input
                        .viewports
                        .entry(egui::ViewportId::ROOT)
                        .or_default()
                        .events
                        .push(egui::ViewportEvent::Close);
                }
                let app = &mut self.app;
                let mut output = self.ctx.run_ui(input, |ui| app.frame(ui, None));
                output.textures_delta.clear();
                output
                    .viewport_output
                    .remove(&egui::ViewportId::ROOT)
                    .map(|out| out.commands)
                    .unwrap_or_default()
            }

            fn until(&mut self, what: &str, done: impl Fn(&HesperusApp) -> bool) {
                let deadline = Instant::now() + Duration::from_secs(30);
                while !done(&self.app) {
                    assert!(Instant::now() < deadline, "never {what}");
                    self.step(vec![]);
                    thread::sleep(Duration::from_millis(5));
                }
            }
        }

        #[test]
        fn an_empty_camera_asks_for_firmware_and_ignores_the_camera_controls() {
            let dir = tempfile::tempdir().unwrap();
            let mut rig = rig(dir.path());
            assert!(rig.app.setup_visible());
            let lever = rig.at(Control::Power);
            rig.mouse(lever, true);
            rig.mouse(lever, false);
            rig.key(Key::O, true);
            rig.key(Key::O, false);
            assert!(!rig.input().power, "the card covers the camera");

            rig.app.storage.setup.dismissed = true;
            rig.key(Key::O, true);
            rig.key(Key::O, false);
            assert!(rig.input().power, "Not now hands the camera back");
        }

        #[test]
        fn a_new_download_while_waiting_for_a_key_starts_over() {
            let dir = tempfile::tempdir().unwrap();
            let locked = dir.path().join("S9___V21.bin");
            std::fs::write(&locked, s9_update(TYPE_ENCRYPTED)).unwrap();
            let open = dir.path().join("S9___V22.zip");
            let bin = s9_update(TYPE_VERBATIM);
            std::fs::write(&open, zipped("S9___V22.bin", &bin)).unwrap();

            let mut rig = rig(dir.path());
            rig.drop_files(&[locked]);
            rig.until("asked for the key", |app| {
                matches!(app.storage.setup.stage, Stage::NeedKey { .. })
            });
            rig.drop_files(&[open]);
            rig.until("installed", |app| {
                matches!(app.storage.setup.stage, Stage::Failed(_))
            });
            let installed = install::Installed::load(&rig.app.storage.files().unwrap());
            assert_eq!(installed.unwrap().file, "S9___V22.bin");
        }

        #[test]
        fn a_dropped_download_installs_and_the_camera_tries_it() {
            let dir = tempfile::tempdir().unwrap();
            let download = dir.path().join("S9___V21.zip");
            let bin = s9_update(TYPE_VERBATIM);
            std::fs::write(&download, zipped("S9___V21.bin", &bin)).unwrap();
            let mut rig = rig(dir.path());
            rig.drop_files(&[download]);
            assert!(rig.app.storage.setup.busy());
            rig.until("finished", |app| !app.storage.setup.busy());

            let files = rig.app.storage.files().unwrap();
            assert!(files.flash().is_file());
            // Synthetic firmware has no boot table, so it can't start, and
            // the card says so instead of going quiet.
            let Stage::Failed(reason) = &rig.app.storage.setup.stage else {
                panic!("{:?}", rig.app.storage.setup.stage);
            };
            assert!(reason.contains("DC-S9 2.1 installed"), "{reason}");
            assert!(rig.app.setup_visible());
        }

        #[test]
        fn a_locked_download_waits_for_its_key() {
            let dir = tempfile::tempdir().unwrap();
            let download = dir.path().join("S9___V21.bin");
            std::fs::write(&download, s9_update(TYPE_ENCRYPTED)).unwrap();
            let notes = dir.path().join("notes.txt");
            std::fs::write(&notes, "no key here").unwrap();
            let key = dir.path().join("camera.key");
            std::fs::write(&key, KEY).unwrap();

            let mut rig = rig(dir.path());
            rig.drop_files(&[download]);
            rig.until("asked for the key", |app| {
                matches!(app.storage.setup.stage, Stage::NeedKey { .. })
            });
            rig.drop_files(&[notes]);
            rig.until("looked at the notes", |app| {
                matches!(
                    app.storage.setup.stage,
                    Stage::NeedKey { note: Some(_), .. }
                )
            });
            rig.drop_files(&[key]);
            rig.until("installed", |app| {
                matches!(app.storage.setup.stage, Stage::Failed(_))
            });
            let files = rig.app.storage.files().unwrap();
            assert!(files.flash().is_file());
            assert!(files.keys().join("update-aes.hex").is_file());
        }

        /// The signature key alone isn't enough: the card says what it
        /// found, keeps it, and installs once the decryption key follows.
        #[test]
        fn the_signature_key_alone_is_kept_and_the_card_waits_for_the_other() {
            use hesperus_firmware::p256;
            use hesperus_firmware::upd::{
                Image, SIGNATURE_LEN, SIGNATURE_OFFSET, refresh_checksum,
            };
            use hesperus_firmware::update::signed_digest;

            let signer = [0x3c; 32];
            // Long enough to cover the signed range.
            let mut data = Builder::new(hesperus_s9::spec::PLATFORM_CODE)
                .key(KEY)
                .partition_at("program", TYPE_ENCRYPTED, 0x80000, vec![0x22; 8192])
                .build();
            let digest = signed_digest(&Image::parse(&data).unwrap()).unwrap();
            let signature = p256::sign(&digest, &signer).unwrap();
            data[SIGNATURE_OFFSET..SIGNATURE_OFFSET + SIGNATURE_LEN].copy_from_slice(&signature);
            refresh_checksum(&mut data);
            let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();

            let dir = tempfile::tempdir().unwrap();
            let download = dir.path().join("S9___V21.zip");
            std::fs::write(&download, zipped("S9___V21.bin", &data)).unwrap();
            let public = dir.path().join("panasonic_pub.hex");
            std::fs::write(&public, hex(&p256::public_key(&signer).unwrap())).unwrap();
            let aes = dir.path().join("keys.md");
            std::fs::write(&aes, format!("# keys\n\naes: {}\n", hex(&KEY))).unwrap();

            let mut rig = rig(dir.path());
            rig.drop_files(&[download]);
            rig.until("asked for the key", |app| {
                matches!(app.storage.setup.stage, Stage::NeedKey { .. })
            });
            rig.drop_files(&[public]);
            rig.until("read the signature key", |app| {
                matches!(
                    app.storage.setup.stage,
                    Stage::NeedKey {
                        note: Some(_),
                        checking: false,
                        ..
                    }
                )
            });
            let Stage::NeedKey { keys, note, .. } = &rig.app.storage.setup.stage else {
                unreachable!();
            };
            assert!(keys.public.is_some() && keys.aes.is_none());
            let note = note.as_ref().unwrap();
            assert!(note.good, "{note:?}");
            assert!(
                note.text
                    .contains("Signature key found in panasonic_pub.hex"),
                "{note:?}"
            );

            rig.drop_files(&[aes]);
            rig.until("installed", |app| {
                matches!(app.storage.setup.stage, Stage::Failed(_))
            });
            let installed = install::Installed::load(&rig.app.storage.files().unwrap());
            assert!(installed.unwrap().signature_checked);
        }

        #[test]
        fn before_firmware_the_panel_has_no_sd_card() {
            let dir = tempfile::tempdir().unwrap();
            let mut rig = rig(dir.path());
            rig.app.panel_open = true;
            rig.app.storage.setup.dismissed = true;
            rig.step(vec![]);
            assert!(!rig.app.storage.asks.contains(&panel::Ask::AddToCard));
            rig.app.storage.asks.push(panel::Ask::Install);
            rig.step(vec![]);
            assert!(rig.app.setup_visible(), "Install… brings the card back");
        }

        #[test]
        fn with_firmware_running_a_drop_goes_onto_the_sd_card() {
            let dir = tempfile::tempdir().unwrap();
            let download = dir.path().join("S9___V22.zip");
            let bin = s9_update(TYPE_VERBATIM);
            std::fs::write(&download, zipped("S9___V22.bin", &bin)).unwrap();
            let mut rig = rig(dir.path());
            rig.app.core = Core::Running(Emulation::spawn(Machine::default(), None, None));
            assert!(!rig.app.setup_visible());

            rig.drop_files(&[download]);
            rig.until("copied", |app| {
                app.storage
                    .card_view(true)
                    .is_some_and(|card| !card.copying && !card.entries.is_empty())
            });
            let card = rig.app.storage.card_view(true).unwrap();
            assert_eq!(card.entries[0].name, "S9___V22.bin");
            assert_eq!(card.fresh.map(|(name, _)| name), Some("S9___V22.bin"));
            assert!(card.root.join("S9___V22.bin").is_file());
            assert!(rig.app.panel_open, "the panel opens to show the card");
        }

        #[test]
        fn the_card_goes_back_in_with_new_files_and_its_files_come_home() {
            let dir = tempfile::tempdir().unwrap();
            let mut rig = rig(dir.path());
            let folder = rig.app.storage.card_view(true).unwrap().root.to_owned();
            std::fs::create_dir_all(&folder).unwrap();
            let machine = Machine::default();
            let slot = machine.card_slot();
            let card = rig.app.storage.card_for_boot();
            assert!(card.is_some());
            rig.app.core = Core::Running(Emulation::spawn(machine, card, None));
            rig.until("the card is in", |app| app.status().card);

            std::fs::write(folder.join("NEW.TXT"), b"from the host").unwrap();
            // The slot itself, since the published status can lag a swap.
            let seated =
                |app: &HesperusApp| app.storage.swap.is_none() && slot.lock().unwrap().is_some();
            rig.until("the card is back in", |app| {
                seated(app)
                    && app
                        .storage
                        .seated
                        .as_ref()
                        .is_some_and(|seated| seated.iter().any(|e| e.name == "NEW.TXT"))
            });
            let seen = tempfile::tempdir().unwrap();
            {
                let mut slot = slot.lock().unwrap();
                let card = slot.as_mut().expect("a card in the slot");
                card_image::sync_to_folder(card.store_mut(), seen.path(), None).unwrap();
            }
            assert!(seen.path().join("NEW.TXT").is_file(), "the camera sees it");

            // Removed from the folder, it stays removed.
            std::fs::remove_file(folder.join("NEW.TXT")).unwrap();
            rig.until("the card is in without it", |app| {
                seated(app)
                    && app
                        .storage
                        .seated
                        .as_ref()
                        .is_some_and(|seated| seated.iter().all(|e| e.name != "NEW.TXT"))
            });
            assert!(!folder.join("NEW.TXT").exists());

            // A file the camera wrote goes to the folder when it stops.
            let written = tempfile::tempdir().unwrap();
            std::fs::write(written.path().join("P1000001.JPG"), b"photo").unwrap();
            let store = card_image::build(written.path()).unwrap().store;
            slot.lock().unwrap().replace(SdCard::new(Box::new(store)));
            rig.app.shut_down(0.0);
            assert!(folder.join("P1000001.JPG").is_file());
        }

        /// A flash whose loader1 turns the camera on and straight off again.
        fn flash_that_powers_off() -> Vec<u8> {
            loader1_flash(false)
        }

        /// A flash whose loader1 turns the camera on, then either drops the
        /// power again or waits with it held.
        fn loader1_flash(stays_on: bool) -> Vec<u8> {
            use hesperus_s9::machine::{PINCTRL_BASE, POWER_HOLD_PIN};
            const LOAD: u32 = 0x0820_0000;
            const CODE: usize = 0x800;
            let mov = |rd: u32, value: u64| {
                let part = |shift: u32| ((value >> (16 * shift)) & 0xFFFF) as u32;
                [
                    0xD280_0000 | part(0) << 5 | rd,
                    0xF2A0_0000 | part(1) << 5 | rd,
                    0xF2C0_0000 | part(2) << 5 | rd,
                    0xF2E0_0000 | part(3) << 5 | rd,
                ]
            };
            let bit = 1u64 << (POWER_HOLD_PIN - 192);
            let mut code = Vec::new();
            code.extend(mov(0, PINCTRL_BASE + 0x34));
            code.extend(mov(1, bit << 16 | bit));
            code.push(0xB900_0001); // str w1, [x0]
            if stays_on {
                code.extend([0xD503_207F, 0x17FF_FFFF]); // wfi; b .-4
            } else {
                code.extend(mov(1, bit << 16));
                code.push(0xB900_0001);
                code.push(0x1400_0000); // b .
            }
            let mut flash = vec![0xFF; 0x4_0000];
            let size = 4 * code.len() as u32;
            for (index, word) in [1, LOAD, LOAD, size, CODE as u32].into_iter().enumerate() {
                flash[4 * index..4 * index + 4].copy_from_slice(&word.to_le_bytes());
            }
            for (index, word) in code.into_iter().enumerate() {
                flash[CODE + 4 * index..CODE + 4 * index + 4].copy_from_slice(&word.to_le_bytes());
            }
            flash
        }

        #[test]
        fn what_the_firmware_writes_to_flash_is_there_at_the_next_start() {
            use hesperus_s9::ftl::{PAGE_SIZE, PAGES_PER_BLOCK};
            let dir = tempfile::tempdir().unwrap();
            let files = CameraFiles::new(dir.path());
            let flash = flash_that_powers_off();
            std::fs::create_dir_all(files.flash().parent().unwrap()).unwrap();
            std::fs::write(files.flash(), &flash).unwrap();
            let mut rig = rig(dir.path());
            let mut machine = Machine::default();
            machine.boot_camera(&flash).unwrap();
            let nand = Arc::clone(machine.flash().unwrap());
            rig.app.core = Core::Running(Emulation::spawn(machine, None, Some(files.clone())));
            // The firmware stores a setting: logical block 8, flash address
            // 0x100000, in a free block with a newer copy number.
            let mut page = vec![0xFF; PAGE_SIZE];
            page[0] = 0xAB;
            nand.lock().unwrap().program(
                100 * PAGES_PER_BLOCK,
                &page,
                &[0, 0, 8, 1, 0xFF, 0xFF, 0xFF, 0xFF],
            );
            rig.app.send(InputEvent::Power(true), 0.0);
            let kept = || std::fs::read(files.flash()).unwrap();
            rig.until("the flash is saved at power-off", |_| {
                kept().get(0x10_0000) == Some(&0xAB)
            });
            assert_eq!(kept()[..0x800], flash[..0x800], "loader1 as it was");
            let booted = Machine::default().boot_camera(&kept());
            assert!(booted.is_ok(), "the saved flash boots");

            assert!(files.controller().is_file(), "the controller's memory too");

            // Unchanged since, so stopping leaves the file alone.
            std::fs::write(files.flash(), b"untouched").unwrap();
            rig.app.shut_down(0.0);
            assert_eq!(kept(), b"untouched");
        }

        #[test]
        fn the_controller_remembers_across_runs_of_the_installed_camera() {
            let dir = tempfile::tempdir().unwrap();
            let files = CameraFiles::new(dir.path());
            std::fs::create_dir_all(files.flash().parent().unwrap()).unwrap();
            std::fs::write(files.flash(), flash_that_powers_off()).unwrap();
            let mut memory = hesperus_s9::ControllerMemory::default();
            memory.registers[12] = 0x02;
            memory.clock_set = true;
            let mut before = Machine::default();
            before.set_controller_memory(memory.clone());
            keep::save_controller(&files.controller(), &before, host_clock()).unwrap();

            let mut rig = rig(dir.path());
            rig.app.boot(&Request::default());
            assert!(matches!(rig.app.core, Core::Running(_)));
            std::fs::remove_file(files.controller()).unwrap();
            rig.app.shut_down(0.0);
            let mut after = Machine::default();
            assert!(keep::load_controller(
                &files.controller(),
                &mut after,
                host_clock()
            ));
            assert_eq!(after.controller_memory(), memory);
        }

        /// The installed camera, booted and on, with loader1 holding the
        /// power until the machine gives up on it after the lever.
        fn running_camera(root: &Path) -> Rig {
            let files = CameraFiles::new(root);
            std::fs::create_dir_all(files.flash().parent().unwrap()).unwrap();
            std::fs::write(files.flash(), loader1_flash(true)).unwrap();
            let mut rig = rig(root);
            rig.app.boot(&Request::default());
            rig.until("the camera is on", |app| app.status().powered);
            rig
        }

        #[test]
        fn closing_the_window_turns_the_camera_off_first() {
            use egui::ViewportCommand::{CancelClose, Close};
            let dir = tempfile::tempdir().unwrap();
            let mut rig = running_camera(dir.path());
            assert_eq!(rig.window(true, true), [CancelClose]);
            assert!(!rig.input().power, "the lever goes to OFF");
            assert!(rig.app.storage.toast.is_some(), "and the window says why");
            let deadline = Instant::now() + Duration::from_secs(60);
            while !rig.window(false, false).contains(&Close) {
                assert!(Instant::now() < deadline, "never closed");
                thread::sleep(Duration::from_millis(5));
            }
            assert!(
                !rig.app.status().powered,
                "it closes once the camera is off"
            );
            let files = CameraFiles::new(dir.path());
            rig.app.shut_down(0.0);
            assert!(files.controller().is_file(), "the settings were kept");
        }

        #[test]
        fn a_second_close_quits_and_the_lever_back_on_stays_open() {
            use egui::ViewportCommand::CancelClose;
            let dir = tempfile::tempdir().unwrap();
            let mut rig = running_camera(dir.path());
            assert_eq!(rig.window(true, true), [CancelClose]);
            assert!(rig.window(true, true).is_empty(), "no second wait");

            rig.app.send(InputEvent::Power(true), 0.0);
            assert!(rig.window(false, true).is_empty());
            assert!(
                rig.app.closing.is_none(),
                "turned back on, so it stays open"
            );
            rig.app.shut_down(0.0);
        }

        #[test]
        fn closing_a_camera_that_keeps_nothing_quits_at_once() {
            let dir = tempfile::tempdir().unwrap();
            let mut rig = rig(dir.path());
            rig.app.core = Core::Running(Emulation::spawn(Machine::default(), None, None));
            assert!(rig.window(true, true).is_empty());
            assert!(rig.app.closing.is_none());
        }

        /// Drops Panasonic's download on an empty camera and checks that it
        /// installs and boots. `HESPERUS_UPDATE` is the ZIP; `HESPERUS_KEYS` is the
        /// file or folder with the keys, which is dropped too.
        #[test]
        #[ignore = "needs Panasonic's download and the update keys"]
        fn real_install() {
            let (Some(download), Some(keys)) =
                (from_env("HESPERUS_UPDATE"), from_env("HESPERUS_KEYS"))
            else {
                return;
            };
            let mut dropped = vec![download];
            if keys.is_dir() {
                let mut found: Vec<_> = std::fs::read_dir(&keys)
                    .unwrap()
                    .map(|e| e.unwrap().path())
                    .collect();
                found.sort();
                dropped.extend(found);
            } else {
                dropped.push(keys);
            }
            let dir = tempfile::tempdir().unwrap();
            let mut rig = rig(dir.path());
            rig.drop_files(&dropped);
            rig.until("installed", |app| !app.storage.setup.busy());
            assert!(
                matches!(rig.app.storage.setup.stage, Stage::Ready),
                "{:?}",
                rig.app.storage.setup.stage
            );
            assert!(matches!(rig.app.core, Core::Running(_)));
            assert!(rig.input().power, "the camera comes back on");
            assert!(rig.app.storage.installed);
            assert!(!rig.app.setup_visible());
            println!("{}", rig.app.firmware.as_deref().unwrap_or("-"));
        }

        type Prepare = Box<dyn Fn(&mut HesperusApp)>;

        /// Renders the install card in each of its states, and the SD card
        /// in the panel, into target/snapshots/install-*.png.
        #[test]
        #[ignore = "writes target/snapshots"]
        fn install_snapshots() {
            use eframe::egui::HoveredFile;

            use crate::snapshot::Canvas;

            let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
            let out = manifest.join("../../target/snapshots");
            std::fs::create_dir_all(&out).unwrap();
            let dir = tempfile::tempdir().unwrap();
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 1000.0));
            let update = Arc::new(install::Update {
                name: "S9___V21.bin".to_owned(),
                data: s9_update(TYPE_ENCRYPTED),
            });
            let shots: [(&str, Prepare, bool); 6] = [
                ("ready", Box::new(|_| {}), false),
                ("hover", Box::new(|_| {}), true),
                (
                    "busy",
                    Box::new(|app| {
                        app.storage.setup.stage = Stage::Busy {
                            title: "Installing DC-S9 2.1".to_owned(),
                            step: "Writing program".to_owned(),
                            fraction: Some(0.63),
                        };
                    }),
                    false,
                ),
                (
                    "key",
                    Box::new(move |app| {
                        app.storage.setup.stage = Stage::NeedKey {
                            update: Arc::clone(&update),
                            keys: install::Keys {
                                aes: None,
                                public: Some([1; 64]),
                            },
                            note: Some(crate::setup::Note {
                                text: "Signature key found in panasonic_pub.hex. The decryption key is in a different file.".into(),
                                good: true,
                            }),
                            checking: false,
                        };
                    }),
                    false,
                ),
                (
                    "failed",
                    Box::new(|app| {
                        app.storage.setup.stage = Stage::Failed(
                            "the file is damaged: its checksum doesn't match. Download it again."
                                .into(),
                        );
                    }),
                    false,
                ),
                (
                    "card",
                    Box::new(|app| {
                        let card = app.storage.card_view(true).unwrap().root.to_owned();
                        std::fs::create_dir_all(card.join("DCIM")).unwrap();
                        std::fs::write(card.join("S9___V21.bin"), s9_update(TYPE_VERBATIM))
                            .unwrap();
                        std::fs::write(card.join("S9___V20.bin"), s9_update(TYPE_VERBATIM))
                            .unwrap();
                        app.core = Core::Running(Emulation::spawn(Machine::default(), None, None));
                        app.firmware = Some("DC-S9 2.1 · 7 images".to_owned());
                        app.storage.installed = true;
                    }),
                    true,
                ),
            ];
            for (name, prepare, hovering) in shots {
                let ctx = Context::default();
                let mut app = HesperusApp::with_camera(&ctx, Camera::plain());
                app.storage = Storage::new(Some(dir.path().to_owned()));
                prepare(&mut app);
                let mut canvas = Canvas::new(1600, 1000, BACKDROP);
                let mut last = None;
                for frame in 1..=20u32 {
                    let input = RawInput {
                        screen_rect: Some(screen),
                        time: Some(f64::from(frame) / 60.0),
                        hovered_files: if hovering {
                            vec![HoveredFile::default()]
                        } else {
                            Vec::new()
                        },
                        ..Default::default()
                    };
                    let mut output = ctx.run_ui(input, |ui| app.frame(ui, None));
                    canvas.update(&output.textures_delta);
                    output.textures_delta.clear();
                    last = Some(ctx.tessellate(output.shapes, output.pixels_per_point));
                }
                canvas.clear(BACKDROP);
                canvas.paint(&last.unwrap(), 1.0);
                image::save_buffer(
                    out.join(format!("install-{name}.png")),
                    &canvas.rgba(),
                    canvas.width as u32,
                    canvas.height as u32,
                    image::ColorType::Rgba8,
                )
                .unwrap();
            }
        }

        #[test]
        fn removing_the_firmware_empties_the_camera() {
            let dir = tempfile::tempdir().unwrap();
            let mut rig = rig(dir.path());
            let files = rig.app.storage.files().unwrap();
            std::fs::create_dir_all(files.flash().parent().unwrap()).unwrap();
            std::fs::write(files.flash(), [0u8; 16]).unwrap();
            rig.app.core = Core::Running(Emulation::spawn(Machine::default(), None, None));
            rig.app.storage.installed = true;
            rig.app.send(InputEvent::Power(true), 0.0);

            rig.app.storage.asks.push(panel::Ask::RemoveFirmware);
            rig.step(vec![]);
            assert!(!files.flash().exists());
            assert!(matches!(rig.app.core, Core::Idle(_)));
            assert!(!rig.input().power);
            assert!(rig.app.setup_visible(), "back to the install card");
        }
    }

    #[test]
    fn dragging_the_monitor_edge_swings_it_out() {
        let mut rig = Rig::new();
        let layout = rig.layout();
        let edge = crate::camera::monitor_edge(&layout);
        let far = edge - vec2(layout.rear.len(172.0), 0.0);
        // A little off level: the stroke still only swings.
        rig.drag(edge, far + vec2(0.0, 25.0), 40);
        let m = rig.input().monitor;
        assert_eq!(m.swing(), Monitor::SWING_CLICK, "{m:?}");
        assert_eq!(m.turn(), 180.0, "a plain swing doesn't turn the screen");
    }

    #[test]
    fn turning_a_closed_monitor_shows_the_hinge_hint() {
        let mut rig = Rig::new();
        let layout = rig.layout();
        let edge = crate::camera::monitor_edge(&layout);
        let top = edge - vec2(layout.rear.len(30.0), layout.rear.len(24.0));
        rig.step(vec![Event::PointerMoved(top)]);
        rig.mouse(top, true);
        for k in 1..=10 {
            let p = top + vec2(0.0, layout.rear.len(3.0) * k as f32);
            rig.step(vec![Event::PointerMoved(p)]);
        }
        assert!(rig.app.camera.hinting());
        assert_eq!(rig.input().monitor, Monitor::OUT, "the hinge holds");
        rig.mouse(top, false);
        rig.step(vec![]);
        assert!(!rig.app.camera.hinting());
    }

    #[test]
    fn m_key_walks_the_presets_along_valid_paths() {
        let mut rig = Rig::new();
        rig.key(Key::M, true);
        rig.key(Key::M, false);
        for _ in 0..120 {
            rig.step(vec![]);
            let m = rig.input().monitor;
            if m.swing() < Monitor::CLEARANCE {
                assert!(m.turn() == 0.0 || m.turn() == 180.0, "{m:?}");
            }
        }
        assert_eq!(rig.input().monitor, Monitor::SIDE);
        rig.key(Key::M, true);
        rig.key(Key::M, false);
        for _ in 0..120 {
            rig.step(vec![]);
        }
        assert_eq!(rig.input().monitor, Monitor::FRONT);
    }

    #[test]
    fn double_click_flips_the_monitor_out_and_back() {
        let mut rig = Rig::new();
        let layout = rig.layout();
        let edge = crate::camera::monitor_edge(&layout);
        rig.step(vec![Event::PointerMoved(edge)]);
        rig.mouse(edge, true);
        rig.mouse(edge, false);
        rig.mouse(edge, true);
        rig.mouse(edge, false);
        for _ in 0..120 {
            rig.step(vec![]);
        }
        assert_eq!(rig.input().monitor, Monitor::SIDE);
    }

    /// Renders the GUI with the photo skin in a few monitor poses and
    /// writes PNGs to target/snapshots for checking by eye or diffing.
    #[test]
    #[ignore = "needs private/photos; writes target/snapshots"]
    fn snapshots() {
        use crate::snapshot::Canvas;
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let dir = private::find_root(manifest).expect("private/ folder");
        let out = manifest.join("../../target/snapshots");
        std::fs::create_dir_all(&out).unwrap();
        let ctx = Context::default();
        let mut app = HesperusApp::with_camera(&ctx, Camera::new(Some(dir)));
        app.panel_open = false;
        app.storage.setup.dismissed = true;
        let sizes = [
            ("", vec2(1600.0, 1000.0)),
            ("native-", vec2(1660.0, 1460.0)),
        ];
        let mut canvas = Canvas::new(1, 1, BACKDROP);
        for (prefix, size) in sizes {
            let screen = Rect::from_min_size(Pos2::ZERO, size);
            canvas.resize(size.x as usize, size.y as usize);
            let mut frame = 0u32;
            let mut run = |app: &mut HesperusApp, frames: u32, canvas: &mut Canvas| {
                let mut last = None;
                for _ in 0..frames {
                    frame += 1;
                    let input = RawInput {
                        screen_rect: Some(screen),
                        time: Some(f64::from(frame) / 60.0),
                        ..Default::default()
                    };
                    let mut output = ctx.run_ui(input, |ui| app.frame(ui, None));
                    canvas.update(&output.textures_delta);
                    output.textures_delta.clear();
                    last = Some(ctx.tessellate(output.shapes, output.pixels_per_point));
                }
                canvas.clear(BACKDROP);
                canvas.paint(&last.unwrap(), 1.0);
            };
            app.send(InputEvent::Power(false), 0.0);
            for _ in 0..600 {
                run(&mut app, 1, &mut canvas);
                if app.camera.skin_note().is_some() || app.camera.ready() {
                    break;
                }
                thread::sleep(Duration::from_millis(50));
            }
            assert!(app.camera.ready(), "{:?}", app.camera.skin_note());
            // Same mode and power as the photos.
            app.send(InputEvent::ModeDial(ModeDial::Program), 0.0);
            app.mode_steps = 1;
            let poses = [
                ("closed", Monitor::OUT),
                ("side", Monitor::SIDE),
                ("front", Monitor::FRONT),
                ("stowed", Monitor::STOWED),
                ("tilted", Monitor::SIDE.moved_toward(150.0, 60.0)),
                ("quarter", Monitor::OUT.moved_toward(50.0, 180.0)),
                ("ajar", Monitor::OUT.moved_toward(10.0, 180.0)),
                ("open30", Monitor::OUT.moved_toward(30.0, 180.0)),
            ];
            let powered = [
                ("on-closed", Monitor::OUT),
                ("on-side", Monitor::SIDE),
                ("on-tilted", Monitor::SIDE.moved_toward(150.0, 60.0)),
            ];
            for (k, (name, pose)) in poses.into_iter().chain(powered).enumerate() {
                if k == poses.len() {
                    app.send(InputEvent::Power(true), 0.0);
                }
                app.send(InputEvent::Monitor(pose), 0.0);
                run(&mut app, 40, &mut canvas);
                let path = out.join(format!("{prefix}{name}.png"));
                image::save_buffer(
                    &path,
                    &canvas.rgba(),
                    canvas.width as u32,
                    canvas.height as u32,
                    image::ColorType::Rgba8,
                )
                .unwrap();
            }
            if prefix.is_empty() {
                let mut plain = HesperusApp::with_camera(&ctx, Camera::plain());
                plain.panel_open = false;
                plain.storage.setup.dismissed = true;
                plain.send(InputEvent::Power(true), 0.0);
                plain.send(
                    InputEvent::Monitor(Monitor::OUT.moved_toward(120.0, 180.0)),
                    0.0,
                );
                run(&mut plain, 40, &mut canvas);
                let path = out.join("plain.png");
                image::save_buffer(
                    &path,
                    &canvas.rgba(),
                    canvas.width as u32,
                    canvas.height as u32,
                    image::ColorType::Rgba8,
                )
                .unwrap();
            }
            let layout = Camera::layout(screen.shrink(MARGIN));
            std::fs::write(
                out.join(format!("{prefix}layout.txt")),
                format!(
                    "{} {} {}\n{} {} {}\n",
                    layout.rear.origin.x,
                    layout.rear.origin.y,
                    layout.rear.scale,
                    layout.top.origin.x,
                    layout.top.origin.y,
                    layout.top.scale
                ),
            )
            .unwrap();
        }
    }

    /// A file named by `var`. Without it the test is skipped, so a run of
    /// every ignored test passes on a machine that doesn't have the file.
    fn from_env(var: &str) -> Option<PathBuf> {
        let path = std::env::var_os(var).map(PathBuf::from);
        if path.is_none() {
            println!("skipped: {var} is not set");
        }
        path
    }

    /// Boots the firmware through the whole GUI, emulator thread and panel
    /// included, and writes the result to target/snapshots. Set
    /// `HESPERUS_FIRMWARE` to a flash image or a `program` partition; without
    /// it, the test boots what the GUI would find in `private/`.
    #[test]
    #[ignore = "needs a firmware image; writes target/snapshots"]
    fn firmware_boot() {
        use crate::snapshot::Canvas;

        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let found = || firmware::discover(private::find_root(manifest).as_deref());
        let Some(image) = std::env::var_os("HESPERUS_FIRMWARE")
            .map(PathBuf::from)
            .or_else(found)
        else {
            println!("skipped: set HESPERUS_FIRMWARE, or install firmware in the GUI");
            return;
        };
        let out = manifest.join("../../target/snapshots");
        std::fs::create_dir_all(&out).unwrap();

        let ctx = Context::default();
        let mut app = HesperusApp::with_camera(&ctx, Camera::plain());
        app.boot(&Request {
            flash: Some(image),
            cmdline: Some(hesperus_s9::boot::BRINGUP_CMDLINE.to_owned()),
            ..Request::default()
        });
        assert!(app.firmware_error.is_none(), "{:?}", app.firmware_error);
        assert!(
            matches!(app.core, Core::Running(_)),
            "the emulator thread did not start"
        );

        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 1000.0));
        let mut canvas = Canvas::new(1600, 1000, BACKDROP);
        let deadline = Instant::now() + Duration::from_secs(180);
        let mut last = None;
        let mut frame = 0u32;
        // A few frames past the marker, so the console view has scrolled to
        // the line the boot ended on.
        let mut settle = 0;
        while Instant::now() < deadline && settle < 4 {
            frame += 1;
            let input = RawInput {
                screen_rect: Some(screen),
                time: Some(f64::from(frame) / 60.0),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| app.frame(ui, None));
            canvas.update(&output.textures_delta);
            output.textures_delta.clear();
            last = Some(ctx.tessellate(output.shapes, output.pixels_per_point));
            settle = if app.console.contains("Run /sbin/init") {
                settle + 1
            } else {
                0
            };
            thread::sleep(Duration::from_millis(16));
        }
        canvas.clear(BACKDROP);
        canvas.paint(&last.unwrap(), 1.0);
        image::save_buffer(
            out.join("firmware-boot.png"),
            &canvas.rgba(),
            canvas.width as u32,
            canvas.height as u32,
            image::ColorType::Rgba8,
        )
        .unwrap();
        println!("{}", app.console);
        assert!(
            app.console.contains("Run /sbin/init"),
            "the boot never reached init:\n{}",
            app.console
        );
    }

    /// Boots a whole flash image in the GUI, presses through the first-start
    /// screens with the keyboard and opens the firmware's menu. Writes the
    /// window and the LCD at each step to target/snapshots. Set
    /// `HESPERUS_FIRMWARE` to the flash image, or install one in the GUI.
    #[test]
    #[ignore = "needs a whole flash image; slow; writes target/snapshots"]
    fn firmware_menu() {
        use crate::snapshot::Canvas;

        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let found = || firmware::discover(private::find_root(manifest).as_deref());
        let Some(image) = std::env::var_os("HESPERUS_FIRMWARE")
            .map(PathBuf::from)
            .or_else(found)
        else {
            println!("skipped: set HESPERUS_FIRMWARE, or install firmware in the GUI");
            return;
        };
        let out = manifest.join("../../target/snapshots");
        std::fs::create_dir_all(&out).unwrap();

        let ctx = Context::default();
        let mut app = HesperusApp::with_camera(&ctx, Camera::plain());
        let files = tempfile::tempdir().unwrap();
        app.storage = Storage::new(Some(files.path().to_owned()));
        app.boot(&Request {
            flash: Some(image),
            ..Request::default()
        });
        assert!(app.firmware_error.is_none(), "{:?}", app.firmware_error);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 1000.0));
        let mut canvas = Canvas::new(1600, 1000, BACKDROP);
        let mut frame = 0u32;
        let mut step = |app: &mut HesperusApp, events: Vec<Event>| {
            frame += 1;
            let input = RawInput {
                screen_rect: Some(screen),
                time: Some(f64::from(frame) / 60.0),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| app.frame(ui, None));
            canvas.update(&output.textures_delta);
            output.textures_delta.clear();
            let shapes = ctx.tessellate(output.shapes, output.pixels_per_point);
            canvas.clear(BACKDROP);
            canvas.paint(&shapes, 1.0);
        };
        let key = |key, pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        // Runs the machine to `at` instructions, keeping the window live.
        fn wait(
            app: &mut HesperusApp,
            step: &mut impl FnMut(&mut HesperusApp, Vec<Event>),
            at: u64,
        ) {
            let deadline = Instant::now() + Duration::from_secs(3600);
            while app.status().instructions < at {
                assert!(Instant::now() < deadline, "the machine stalled");
                assert!(
                    matches!(app.status().run_state, RunState::Running),
                    "{:?}",
                    app.status().run_state
                );
                step(app, vec![]);
                thread::sleep(Duration::from_millis(50));
            }
        }
        let lcd = |app: &HesperusApp, name: &str| {
            let Core::Running(emu) = &app.core else {
                panic!("not running");
            };
            let published = emu.published.lock().unwrap();
            let [w, h] = published.lcd_size;
            image::save_buffer(
                out.join(format!("{name}.png")),
                &published.lcd,
                w as u32,
                h as u32,
                image::ColorType::Rgba8,
            )
            .unwrap();
            published
                .lcd
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[..3] != [0, 0, 0])
                .count()
        };

        for &(at, pressed, name) in MENU_SCRIPT {
            wait(&mut app, &mut step, at);
            if let Some(k) = pressed {
                step(&mut app, vec![key(k, true)]);
                let release = app.status().instructions + TAP;
                wait(&mut app, &mut step, release);
                step(&mut app, vec![key(k, false)]);
            }
            if !name.is_empty() {
                // Give the display task a frame to show the result.
                let settled = app.status().instructions + SETTLE;
                wait(&mut app, &mut step, settled);
                let lit = lcd(&app, name);
                let status = app.status();
                println!(
                    "{name}: {lit} lit pixels after {} instructions, {:.2} s",
                    status.instructions,
                    status.cycles as f64 / 1e9
                );
                assert!(lit > 0, "{name}: the LCD is blank");
            }
        }
        image::save_buffer(
            out.join("firmware-menu.png"),
            &canvas.rgba(),
            canvas.width as u32,
            canvas.height as u32,
            image::ColorType::Rgba8,
        )
        .unwrap();

        // The camera set the card up; its folders come back on shutdown.
        assert!(app.status().card);
        let card = app.storage.card_view(true).unwrap().root.to_owned();
        app.shut_down(0.0);
        assert!(card.join("PRIVATE").is_dir(), "the camera's folders");
    }

    /// Boots a whole flash image in the GUI, then turns the camera off and
    /// on with the lever twice. The camera has to turn itself off, and come
    /// back with something on the LCD. Prints how long each step took.
    #[test]
    #[ignore = "needs a whole flash image; slow"]
    fn firmware_power_cycle() {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let found = || firmware::discover(private::find_root(manifest).as_deref());
        let Some(image) = std::env::var_os("HESPERUS_FIRMWARE")
            .map(PathBuf::from)
            .or_else(found)
        else {
            println!("skipped: set HESPERUS_FIRMWARE, or install firmware in the GUI");
            return;
        };
        let ctx = Context::default();
        let mut app = HesperusApp::with_camera(&ctx, Camera::plain());
        let files = tempfile::tempdir().unwrap();
        app.storage = Storage::new(Some(files.path().to_owned()));
        let started = Instant::now();
        app.boot(&Request {
            flash: Some(image),
            ..Request::default()
        });
        assert!(app.firmware_error.is_none(), "{:?}", app.firmware_error);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 1000.0));
        let mut frame = 0u32;
        let lit = |app: &HesperusApp| {
            let Core::Running(emu) = &app.core else {
                panic!("not running");
            };
            let published = emu.published.lock().unwrap();
            published
                .lcd
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[..3] != [0, 0, 0])
        };
        // Steps the window until `done`, at most two minutes.
        let mut until = |app: &mut HesperusApp, what: &str, done: &dyn Fn(&HesperusApp) -> bool| {
            let from = Instant::now();
            while !done(app) {
                assert!(
                    from.elapsed() < Duration::from_secs(120),
                    "{what}: timed out"
                );
                assert!(
                    matches!(app.status().run_state, RunState::Running),
                    "{what}: {:?}",
                    app.status().run_state
                );
                frame += 1;
                let input = RawInput {
                    screen_rect: Some(screen),
                    time: Some(f64::from(frame) / 60.0),
                    ..Default::default()
                };
                let _ = ctx.run_ui(input, |ui| app.frame(ui, None));
                thread::sleep(Duration::from_millis(20));
            }
            println!("{what}: {:.1} s", from.elapsed().as_secs_f64());
        };
        until(&mut app, "first boot", &lit);
        println!(
            "(boot started {:.1} s ago)",
            started.elapsed().as_secs_f64()
        );
        for round in 1..=2 {
            app.tap(Action::Power, 0.0);
            assert!(!app.input.power);
            until(&mut app, &format!("off {round}"), &|app| {
                !app.status().powered && !lit(app)
            });
            app.tap(Action::Power, 0.0);
            until(&mut app, &format!("on {round}"), &|app| {
                app.status().powered && lit(app)
            });
        }
    }

    /// Instructions a key stays down, and the wait after it before the LCD
    /// is read. The application polls the keys every frame or two.
    const TAP: u64 = 60_000_000;
    const SETTLE: u64 = 500_000_000;

    /// (instructions, key, LCD snapshot name). The first start asks for the
    /// time zone and the clock before anything else.
    const MENU_SCRIPT: &[(u64, Option<Key>, &str)] = &[
        (700_000_000, None, "menu-00-time-zone-prompt"),
        (1_000_000_000, Some(Key::Enter), "menu-01-time-zone"),
        (1_700_000_000, Some(Key::Enter), "menu-02-clock-prompt"),
        (2_400_000_000, Some(Key::Enter), "menu-03-clock-set"),
        (3_100_000_000, Some(Key::ArrowUp), "menu-04-clock-changed"),
        (3_800_000_000, Some(Key::Enter), "menu-05-clock-done"),
        (4_500_000_000, Some(Key::Enter), "menu-06-lens-prompt"),
        (5_200_000_000, Some(Key::Enter), "menu-07-live-view"),
        (5_900_000_000, Some(Key::Enter), "menu-08-menu"),
    ];

    /// Renders the README images into docs/images. Uses the plain drawing
    /// only, so the output is safe to commit.
    #[test]
    #[ignore = "writes docs/images"]
    fn showcase() {
        use crate::snapshot::Canvas;
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let out = manifest.join("../../docs/images");
        std::fs::create_dir_all(&out).unwrap();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 1000.0));
        let shots = [
            ("showcase-rear", true, Monitor::OUT),
            (
                "showcase-tilted",
                false,
                Monitor::SIDE.moved_toward(150.0, 60.0),
            ),
        ];
        for (name, panel, pose) in shots {
            let ctx = Context::default();
            let mut app = HesperusApp::with_camera(&ctx, Camera::plain());
            app.panel_open = panel;
            app.storage.setup.dismissed = true;
            let mut canvas = Canvas::new(1600, 1000, BACKDROP);
            let mut frame = 0u32;
            let mut run = |app: &mut HesperusApp, frames: u32, canvas: &mut Canvas| {
                let mut last = None;
                for _ in 0..frames {
                    frame += 1;
                    let input = RawInput {
                        screen_rect: Some(screen),
                        time: Some(f64::from(frame) / 60.0),
                        ..Default::default()
                    };
                    let mut output = ctx.run_ui(input, |ui| app.frame(ui, None));
                    canvas.update(&output.textures_delta);
                    output.textures_delta.clear();
                    last = Some(ctx.tessellate(output.shapes, output.pixels_per_point));
                }
                canvas.clear(BACKDROP);
                canvas.paint(&last.unwrap(), 1.0);
            };
            run(&mut app, 2, &mut canvas);
            let events = [
                InputEvent::Power(true),
                InputEvent::ModeDial(ModeDial::Program),
                InputEvent::Rotate {
                    dial: Dial::Front,
                    detents: 2,
                },
                InputEvent::Rotate {
                    dial: Dial::Control,
                    detents: -1,
                },
                InputEvent::Monitor(pose),
            ];
            for (k, event) in (0u32..).zip(events) {
                app.send(event, f64::from(2 + 6 * k) / 60.0);
                run(&mut app, 6, &mut canvas);
            }
            // The dial drawing follows mode_steps, which send() doesn't touch.
            app.mode_steps = 1;
            run(&mut app, 60, &mut canvas);
            image::save_buffer(
                out.join(format!("{name}.png")),
                &canvas.rgba(),
                canvas.width as u32,
                canvas.height as u32,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
    }
}
