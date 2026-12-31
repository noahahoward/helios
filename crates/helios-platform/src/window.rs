//! Where a window can go, and which windows are Helios' own.
use helios_core::Rect;
use std::sync::{Mutex, PoisonError};

/// A place for a whole window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area {
    /// All of the display beside the menu bar and the Dock.
    Fill,
    /// The full screen of the system: a space of its own, without menu bar and Dock.
    FullScreen,
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    /// As large as it is, in the middle.
    Middle,
}

impl Area {
    pub const ALL: [Area; 11] = [
        Area::Fill,
        Area::FullScreen,
        Area::Left,
        Area::Right,
        Area::Top,
        Area::Bottom,
        Area::TopLeft,
        Area::TopRight,
        Area::BottomLeft,
        Area::BottomRight,
        Area::Middle,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Area::Fill => "fill",
            Area::FullScreen => "full screen",
            Area::Left => "left half",
            Area::Right => "right half",
            Area::Top => "top half",
            Area::Bottom => "bottom half",
            Area::TopLeft => "top left",
            Area::TopRight => "top right",
            Area::BottomLeft => "bottom left",
            Area::BottomRight => "bottom right",
            Area::Middle => "middle",
        }
    }

    /// In the part of the display that windows may use. `window` is where it is now.
    pub fn on(self, free: Rect, window: Rect) -> Rect {
        let (wide, high) = (free.width / 2.0, free.height / 2.0);
        let part = |right: bool, low: bool, width: f64, height: f64| {
            Rect::new(free.x + if right { wide } else { 0.0 }, free.y + if low { high } else { 0.0 }, width, height)
        };
        match self {
            Area::Fill | Area::FullScreen => free,
            Area::Left => part(false, false, wide, free.height),
            Area::Right => part(true, false, wide, free.height),
            Area::Top => part(false, false, free.width, high),
            Area::Bottom => part(false, true, free.width, high),
            Area::TopLeft => part(false, false, wide, high),
            Area::TopRight => part(true, false, wide, high),
            Area::BottomLeft => part(false, true, wide, high),
            Area::BottomRight => part(true, true, wide, high),
            Area::Middle => {
                let (width, height) = (window.width.min(free.width), window.height.min(free.height));
                Rect::new(free.x + (free.width - width) / 2.0, free.y + (free.height - height) / 2.0, width, height)
            }
        }
    }
}

/// The programs of browser windows Helios has opened for itself. To the system each is one more copy of the user's browser, and nothing
/// the user says about their browser is meant for it.
static OWN: Mutex<Vec<u32>> = Mutex::new(vec![]);

/// As long as this lives, the window counts as Helios' own.
#[derive(Debug)]
pub struct Own(u32);
impl Own {
    pub fn new(pid: u32) -> Self {
        OWN.lock().unwrap_or_else(PoisonError::into_inner).push(pid);
        Self(pid)
    }
}
impl Drop for Own {
    fn drop(&mut self) {
        let mut all = OWN.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(at) = all.iter().position(|pid| *pid == self.0) {
            all.swap_remove(at);
        }
    }
}
pub fn is_own(pid: u32) -> bool {
    OWN.lock().unwrap_or_else(PoisonError::into_inner).contains(&pid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_and_quarters_fit_together() {
        let (free, window) = (Rect::new(100.0, 30.0, 1000.0, 600.0), Rect::new(0.0, 0.0, 400.0, 900.0));
        let on = |area: Area| area.on(free, window);
        assert_eq!((on(Area::Fill), on(Area::Left)), (free, Rect::new(100.0, 30.0, 500.0, 600.0)));
        assert_eq!((on(Area::Right), on(Area::Bottom)), (Rect::new(600.0, 30.0, 500.0, 600.0), Rect::new(100.0, 330.0, 1000.0, 300.0)));
        assert_eq!((on(Area::TopRight), on(Area::BottomLeft)), (Rect::new(600.0, 30.0, 500.0, 300.0), Rect::new(100.0, 330.0, 500.0, 300.0)));
        assert_eq!(on(Area::Middle), Rect::new(400.0, 30.0, 400.0, 600.0), "never larger than the display");
        let mut words = Area::ALL.map(Area::word).to_vec();
        words.dedup();
        assert_eq!(words.len(), Area::ALL.len());
    }

    #[test]
    fn a_window_is_own_as_long_as_it_is_there() {
        let own = Own::new(4_000_001);
        assert!(is_own(4_000_001) && !is_own(4_000_002));
        drop(own);
        assert!(!is_own(4_000_001));
    }
}
