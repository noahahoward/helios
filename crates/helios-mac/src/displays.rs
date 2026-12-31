use crate::{ffi::*, text};
use helios_core::Rect;
use helios_platform::{Display, Displays};
use objc2::MainThreadMarker;
use objc2_app_kit::NSScreen;
use objc2_foundation::NSNumber;

/// Where the displays are right now, from the top left of the main one.
pub fn displays(main: MainThreadMarker) -> Displays {
    let screens = NSScreen::screens(main);
    let one = |screen: &NSScreen| {
        let number = screen.deviceDescription().objectForKey(&text("NSScreenNumber"))?;
        let id = number.downcast::<NSNumber>().ok()?.as_u32();
        // SAFETY: both only read, and take any number.
        let (r, main) = unsafe { (CGDisplayBounds(id), CGMainDisplayID()) };
        Some(Display {
            id,
            bounds: Rect::new(r.x, r.y, r.width, r.height),
            scale: screen.backingScaleFactor(),
            name: screen.localizedName().to_string(),
            is_main: id == main,
        })
    };
    Displays(screens.iter().filter_map(|screen| one(&screen)).collect())
}

/// With a closed lid the microphone of a MacBook hears nothing. From any thread.
pub(crate) fn is_lid_open() -> bool {
    let (mut all, mut count) = ([0u32; 16], 0);
    // SAFETY: there is room for 16 displays, and the other call only reads.
    unsafe {
        CGGetActiveDisplayList(16, all.as_mut_ptr(), &raw mut count) == 0 && all.iter().take(count as usize).any(|display| CGDisplayIsBuiltin(*display) != 0)
    }
}
