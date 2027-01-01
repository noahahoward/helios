//! The camera in the bar. It is off until the user clicks, and it is on only while the bar is open and the model that answers
//! is here and can see. The newest frame lives in the system part; here only the small preview is held.
use super::*;
use helios_agent::CameraPicture;
use helios_core::{emergency::EmergencyStop, settings::CAMERA};
use helios_platform::picture;
use helios_screens::CameraState;
use std::sync::mpsc;

/// How often the preview is drawn anew.
const PREVIEW_EVERY: Duration = Duration::from_millis(100);
/// Pixels of the preview, which is 128 × 72 points.
const PREVIEW_PIXELS: u32 = 256 * 144;
/// A camera that shows nothing for so long does not work.
const NOTHING_FOR: Duration = Duration::from_secs(5);

pub(super) struct Cameras {
    camera: Arc<dyn Camera>,
    /// The user has switched it on.
    on: Cell<bool>,
    /// The number of the click that waits for the system's answer.
    asks: Cell<Option<u32>>,
    /// How often macOS has been asked and has not answered. A click that is taken back does not take its question off the
    /// screen.
    pub(super) unanswered: Cell<u32>,
    clicks: Cell<u32>,
    /// How often anything had been stopped at the click.
    stops: Cell<u64>,
    pictured: Cell<Instant>,
    /// The cameras as the settings show them now, by their rows.
    listed: RefCell<Vec<String>>,
    watching: Timer,
    send: mpsc::Sender<(u32, bool)>,
    answers: mpsc::Receiver<(u32, bool)>,
}

impl Cameras {
    pub(super) fn new(camera: Arc<dyn Camera>, emergency: &EmergencyStop) -> Self {
        let stopped = camera.clone();
        emergency.register(StopPart::Camera, move || {
            stopped.stop();
            stopped.wait_until_off();
        });
        let (send, answers) = mpsc::channel();
        let (on, asks, unanswered, clicks, stops, listed) = Default::default();
        Self { camera, on, asks, unanswered, clicks, stops, listed, pictured: Cell::new(Instant::now()), watching: Timer::default(), send, answers }
    }
}

impl App {
    pub(super) fn connect_camera(&self) {
        let state = self.bar_window.global::<CameraState>();
        let me = self.me.clone();
        state.on_toggle(move || {
            if let Some(app) = me.upgrade() {
                app.toggle_camera();
            }
        });
        let me = self.me.clone();
        state.on_stop(move || {
            if let Some(app) = me.upgrade() {
                app.camera_off();
            }
        });
    }

    pub(super) fn connect_camera_settings(&self, window: &SettingsWindow) {
        let me = self.me.clone();
        window.global::<CameraState>().on_choose(move |row| {
            if let Some(app) = me.upgrade() {
                app.choose_camera(row);
            }
        });
    }

    /// Never for a model on another server, whatever it can see.
    fn camera_offered(&self) -> bool {
        let sees = || self.shelf.as_ref().and_then(|shelf| shelf.keeper().model()).is_some_and(|model| model.vision.is_some());
        self.camera.is_some() && !self.asks_outside() && sees()
    }

    pub(super) fn camera_asks(&self) -> bool {
        self.camera.as_ref().is_some_and(|cameras| cameras.asks.get().is_some())
    }

    /// Whether it may be on now, or come on after the answer to a click that was made then.
    fn camera_may(&self, cameras: &Cameras) -> bool {
        let is_free = {
            let model = self.model.borrow();
            !model.arbiter.is_locked() && model.arbiter.stops() == cameras.stops.get()
        };
        is_free && self.bar_is_open.get() && self.camera_offered()
    }

    /// The button in the bar. The only way the camera comes on.
    fn toggle_camera(&self) {
        let Some(cameras) = &self.camera else { return };
        if cameras.on.get() || cameras.asks.get().is_some() {
            return self.camera_off();
        }
        cameras.stops.set(self.model.borrow().arbiter.stops());
        if !self.camera_may(cameras) {
            return;
        }
        let allowed = self.access.borrow().state(Permission::Camera);
        if matches!(allowed, Allowed::All | Allowed::NotNeeded) {
            return self.start_camera(cameras);
        }
        let click = cameras.clicks.get() + 1;
        cameras.clicks.set(click);
        cameras.asks.set(Some(click));
        cameras.unanswered.set(cameras.unanswered.get() + 1);
        let send = cameras.send.clone();
        self.ask_the_system(|| {
            cameras.camera.ask(Box::new(move |yes| {
                if send.send((click, yes)).is_ok() {
                    later(App::camera_news);
                }
            }));
        });
    }

    /// The system has answered.
    pub(super) fn camera_news(&self) {
        let Some(cameras) = &self.camera else { return };
        while let Ok((click, yes)) = cameras.answers.try_recv() {
            cameras.unanswered.set(cameras.unanswered.get().saturating_sub(1));
            if cameras.asks.get() != Some(click) {
                continue; // the user has taken the click back
            }
            cameras.asks.set(None);
            if self.access.borrow_mut().refresh() {
                self.refresh_permissions();
            }
            if !self.camera_may(cameras) {
                continue;
            }
            if yes {
                self.start_camera(cameras);
            } else {
                self.model.borrow_mut().tell_aside(Problem::new(ErrorCode::CameraNotAllowed));
                self.refresh();
            }
            // The system's question has had the keyboard.
            let bar = self.bar_window.window().window_handle();
            self.desk.come_forward(&bar);
            self.bar_window.invoke_take_focus();
        }
    }

    fn start_camera(&self, cameras: &Cameras) {
        let wanted = self.settings.get(&CAMERA);
        match cameras.camera.start(Some(wanted.as_str()).filter(|wanted| !wanted.is_empty())) {
            Ok(()) => {
                cameras.on.set(true);
                cameras.pictured.set(Instant::now());
                let me = self.me.clone();
                cameras.watching.start(TimerMode::Repeated, PREVIEW_EVERY, move || {
                    if let Some(app) = me.upgrade() {
                        app.watch_camera();
                    }
                });
                self.show_camera();
                self.check_camera(); // a stop may have come in between
            }
            Err(problem) => {
                self.model.borrow_mut().tell_aside(problem);
                self.refresh();
            }
        }
    }

    /// At once, from whatever state.
    pub(super) fn camera_off(&self) {
        let Some(cameras) = &self.camera else { return };
        cameras.asks.set(None);
        if cameras.on.replace(false) {
            cameras.camera.stop();
            cameras.watching.stop();
            self.show_camera();
        }
    }

    /// Switches it off if something has changed that does not let it be on.
    pub(super) fn check_camera(&self) {
        if let Some(cameras) = &self.camera
            && (cameras.on.get() || cameras.asks.get().is_some())
            && !self.camera_may(cameras)
        {
            self.camera_off();
        }
        self.bar_window.global::<CameraState>().set_offered(self.bar_is_open.get() && self.camera_offered());
    }

    fn watch_camera(&self) {
        self.check_camera();
        let Some(cameras) = self.camera.as_ref().filter(|cameras| cameras.on.get()) else { return };
        if let Some(frame) = cameras.camera.newest() {
            cameras.pictured.set(Instant::now());
            let small = picture::shrunk(frame, PREVIEW_PIXELS);
            let pixels = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&small.rgba, small.width, small.height);
            let state = self.bar_window.global::<CameraState>();
            state.set_picture(slint::Image::from_rgba8(pixels));
            state.set_has_picture(true);
        } else if !cameras.camera.is_on() || cameras.pictured.get().elapsed() > NOTHING_FOR {
            self.camera_off();
            self.model.borrow_mut().tell_aside(Problem::new(ErrorCode::NoCamera));
            self.refresh();
        }
    }

    /// The frame that goes with what is sent now. An error while the camera is on and has none: then nothing is sent yet.
    pub(super) fn camera_picture(&self) -> Result<Option<CameraPicture>, ()> {
        self.check_camera();
        let Some(cameras) = self.camera.as_ref().filter(|cameras| cameras.on.get()) else { return Ok(None) };
        let frame = cameras.camera.newest().ok_or(())?;
        match cameras.camera.jpeg(&frame) {
            Ok(jpeg) => Ok(Some(CameraPicture(jpeg))),
            Err(problem) => {
                self.model.borrow_mut().tell_aside(problem);
                self.refresh();
                Err(())
            }
        }
    }

    /// Every place that says whether the camera is on.
    pub(super) fn show_camera(&self) {
        let on = self.camera.as_ref().is_some_and(|cameras| cameras.on.get());
        let state = self.bar_window.global::<CameraState>();
        state.set_on(on);
        if !on {
            state.set_picture(slint::Image::default()); // it holds the last frame
            state.set_has_picture(false);
        }
        self.status.global::<CameraState>().set_on(on);
        if let Some(tray) = &*self.tray.borrow() {
            tray.set_camera(on);
        }
    }

    /// For the settings, when they open. Looking for cameras switches none on.
    pub(super) fn list_cameras(&self) {
        let windows = self.windows.borrow();
        let (Some(cameras), Some(window)) = (&self.camera, &windows.settings) else { return };
        let devices = cameras.camera.devices();
        let chosen = self.settings.get(&CAMERA);
        cameras.listed.replace(devices.iter().map(|device| device.id.clone()).collect());
        let state = window.global::<CameraState>();
        state.set_chosen(devices.iter().position(|device| device.id == chosen).map_or(0, |at| at as i32 + 1));
        state.set_devices(list(std::iter::once("System's default".into()).chain(devices.iter().map(|device| device.name.as_str().into()))));
    }

    /// Takes effect at the next click. One that is on goes off, so that none comes on by itself.
    fn choose_camera(&self, row: i32) {
        let Some(cameras) = &self.camera else { return };
        // What the row showed, also if one has been plugged in or out since.
        let id = usize::try_from(row - 1).ok().and_then(|at| cameras.listed.borrow().get(at).cloned());
        self.camera_off();
        self.keep(&CAMERA, id.unwrap_or_default());
        self.list_cameras();
    }

    /// Whether the message on the screen says that there is no camera.
    pub(super) fn misses_camera(&self) -> bool {
        matches!(&self.model.borrow().activity().phase, Phase::Failed(problem) if problem.code == ErrorCode::NoCamera)
    }
}
