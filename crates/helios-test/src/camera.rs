//! A camera that sees what a test says, and counts how often it was switched on and off.
use helios_core::{ErrorCode, Problem, Rect, Result};
use helios_platform::{Camera, CameraDevice, Picture, camera::pick};
use std::sync::{Arc, Mutex, MutexGuard};

type Then = Box<dyn FnOnce(bool) + Send>;

#[derive(Default)]
struct State {
    devices: Vec<CameraDevice>,
    /// The one that runs now.
    on: Option<String>,
    starts: usize,
    stops: usize,
    /// What the next frames look like. None: no frame has come yet.
    brightness: Option<u8>,
    refuses: Option<ErrorCode>,
    asked: Vec<Then>,
}

#[derive(Default)]
pub struct FakeCamera(Mutex<State>);

impl FakeCamera {
    /// With a built-in camera, which is the default, and one that was plugged in.
    pub fn new() -> Arc<Self> {
        let camera = Self::default();
        camera.state().devices = ["Built-in camera", "Desk camera"].map(|name| CameraDevice { id: name.into(), name: name.into() }).to_vec();
        camera.state().brightness = Some(100);
        Arc::new(camera)
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }
    pub fn starts(&self) -> usize {
        self.state().starts
    }
    pub fn stops(&self) -> usize {
        self.state().stops
    }
    /// The device that runs now.
    pub fn on(&self) -> Option<String> {
        self.state().on.clone()
    }
    /// What the next frames look like. None: none comes.
    pub fn show(&self, brightness: Option<u8>) {
        self.state().brightness = brightness;
    }
    pub fn refuses(&self, why: Option<ErrorCode>) {
        self.state().refuses = why;
    }
    /// How many questions for the permission wait for their answer.
    pub fn asked(&self) -> usize {
        self.state().asked.len()
    }
    /// The user answers them.
    pub fn answer(&self, yes: bool) {
        let asked = std::mem::take(&mut self.state().asked);
        asked.into_iter().for_each(|then| then(yes));
    }
    /// It goes away, such as a camera that is unplugged.
    pub fn unplug(&self, id: &str) {
        let mut state = self.state();
        state.devices.retain(|device| device.id != id);
        state.on.take_if(|on| on == id);
    }
}

impl Camera for FakeCamera {
    fn devices(&self) -> Vec<CameraDevice> {
        self.state().devices.clone()
    }
    fn ask(&self, then: Box<dyn FnOnce(bool) + Send>) {
        self.state().asked.push(then);
    }
    fn start(&self, device: Option<&str>) -> Result<()> {
        let mut state = self.state();
        if let Some(why) = state.refuses {
            return Err(Problem::new(why));
        }
        let id = pick(&state.devices, device).ok_or_else(|| Problem::new(ErrorCode::NoCamera))?.id.clone();
        state.on = Some(id);
        state.starts += 1;
        Ok(())
    }
    fn newest(&self) -> Option<Picture> {
        let state = self.state();
        let grey = state.brightness.filter(|_| state.on.is_some())?;
        Some(Picture { rgba: [grey, grey, grey, 255].repeat(64 * 36), width: 64, height: 36, captured: Rect::default() })
    }
    /// The beginning of a JPEG, and the brightness of the picture.
    fn jpeg(&self, picture: &Picture) -> Result<Vec<u8>> {
        Ok(vec![0xFF, 0xD8, picture.rgba.first().copied().unwrap_or(0)])
    }
    fn stop(&self) {
        let mut state = self.state();
        state.stops += 1;
        state.on = None;
    }
    fn is_on(&self) -> bool {
        self.state().on.is_some()
    }
}
