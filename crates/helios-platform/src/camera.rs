//! The camera. It is off until the user switches it on, and only the newest frame is kept, in memory. Nothing here or behind it
//! writes a picture to disk or into a log.
use crate::{Picture, Result};

/// The most pixels of a frame that is handed out.
pub const CAMERA_PIXELS: u32 = 1_024_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraDevice {
    /// The same after a restart and after it was plugged in again.
    pub id: String,
    pub name: String,
}

pub trait Camera: Send + Sync {
    /// The system's default first. Switches nothing on.
    fn devices(&self) -> Vec<CameraDevice>;
    /// Asks the user for the camera, with the system's own question if it has not been answered yet. `then` is called once,
    /// from any thread, also if the answer was given long ago.
    fn ask(&self, then: Box<dyn FnOnce(bool) + Send>);
    /// Switches on this one, or the system's default if it is not named or gone. Returns at once, the frames follow.
    /// `CameraNotAllowed` without the permission, and nothing is asked.
    fn start(&self, device: Option<&str>) -> Result<()>;
    /// The newest frame, with at most `CAMERA_PIXELS`. None if there is none yet, or none that is new.
    fn newest(&self) -> Option<Picture>;
    /// The way models take it.
    fn jpeg(&self, picture: &Picture) -> Result<Vec<u8>>;
    /// Switches it off and drops the last frame. Does not wait, from any thread. A start that is on its way is undone.
    fn stop(&self);
    /// False after `stop`, and also if the camera has ended by itself, such as one that was unplugged.
    fn is_on(&self) -> bool;
    /// Returns when the device is really off.
    fn wait_until_off(&self) {}
}

/// The one the user chose, or the system's default, which stands first.
pub fn pick<'a>(devices: &'a [CameraDevice], wanted: Option<&str>) -> Option<&'a CameraDevice> {
    devices.iter().find(|device| Some(device.id.as_str()) == wanted).or(devices.first())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_that_is_gone_falls_back_to_the_default() {
        let device = |id: &str| CameraDevice { id: id.into(), name: id.to_uppercase() };
        let there = [device("built-in"), device("usb")];
        let id = |wanted| pick(&there, wanted).map(|device| device.id.as_str());
        assert_eq!((id(None), id(Some("usb")), id(Some("gone")), id(Some(""))), (Some("built-in"), Some("usb"), Some("built-in"), Some("built-in")));
        assert_eq!(pick(&[], Some("usb")), None);
    }
}
