//! How the orb pulls itself out of the corner of the screen when the mouse is thrown there. Only numbers: where it is at which moment, and when the
//! trackpad taps. Nobody hits the corner by accident and stays there, so it has to be held until the orb comes free.
use helios_core::tunables::CORNER_HOLD;
use helios_platform::Tap;

/// Seconds after it has come free in which it swings into its place.
const SWINGS: f64 = 0.42;
/// Seconds in which it slips back if the mouse leaves too early.
const SLIPS: f64 = 0.16;
/// How far it gets while it is still held, as a part of the way.
const HELD: f64 = 0.44;
/// When it reaches its place for the first time, which is where its way ends. After that it only swings.
const ARRIVES: f64 = CORNER_HOLD + 0.075;
/// The first tap, and the time to the second one.
const FIRST_TAP: (f64, f64) = (0.03, 0.07);
/// Each gap between two taps is this part of the one before, until they are as fast as they get.
const FASTER: f64 = 0.8;
const FASTEST: f64 = 0.016;

/// When the trackpad taps for the nth time, and how strong. Closer and closer together until the orb is in its place.
pub fn tap(number: usize) -> Option<(f64, Tap)> {
    let (mut at, mut gap) = FIRST_TAP;
    for _ in 0..number {
        at += gap;
        gap = (gap * FASTER).max(FASTEST);
    }
    let how = match at / ARRIVES {
        ..0.35 => Tap::Light,
        0.35..0.65 => Tap::Middle,
        _ => Tap::Strong,
    };
    (at <= ARRIVES).then_some((at, how))
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Shape {
    /// From the corner (0) to its place (1). It may swing a little beyond.
    pub reach: f64,
    /// Across the way, as a part of its size at rest.
    pub size: f64,
    /// How thick the band is that still holds it. 0: it is free.
    pub band: f64,
}

/// `seconds` since the mouse came into the corner. None when it is in its place. `still`: for somebody who wants less motion.
pub fn pulling(seconds: f64, still: bool) -> Option<Shape> {
    let held = (seconds / CORNER_HOLD).clamp(0.0, 1.0);
    if seconds < CORNER_HOLD {
        let pulls = 1.0 - (1.0 - held).powi(2);
        // It strains: the further out, the faster and the wider it trembles.
        let trembles = if still { 0.0 } else { (seconds * (34.0 + 46.0 * held)).sin() * held };
        return Some(Shape { reach: HELD * pulls + 0.035 * trembles, size: 0.55 + 0.35 * held - 0.05 * trembles, band: 1.0 - 0.72 * held });
    }
    let free = seconds - CORNER_HOLD;
    if still || free >= SWINGS {
        return None;
    }
    let swing = (-9.0 * free).exp();
    Some(Shape {
        reach: 1.0 - (1.0 - HELD) * swing * (21.0 * free).cos(),
        size: 1.0 + 0.16 * swing * (26.0 * free).sin(),
        // It snaps.
        band: (0.28 * (1.0 - free / 0.07)).max(0.0),
    })
}

/// The mouse has left: back into the corner, from where it was. None when it is gone.
pub fn slipping(from: Shape, seconds: f64) -> Option<Shape> {
    let left = 1.0 - seconds / SLIPS;
    (left > 0.0).then_some(Shape { reach: from.reach * left * left, size: from.size * (0.4 + 0.6 * left), band: from.band })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(still: bool) -> Vec<(f64, Shape)> {
        (0..200).map(|i| f64::from(i) / 120.0).map_while(|at| Some((at, pulling(at, still)?))).collect()
    }

    #[test]
    fn it_strains_comes_free_and_swings_into_its_place() {
        let all = all(false);
        let (held, free) = all.split_at(all.partition_point(|(at, _)| *at < CORNER_HOLD));
        assert!(held[0].1.reach < 0.02 && held.iter().all(|(_, shape)| shape.reach < 0.5 && shape.band > 0.2), "held until the end");
        assert!(free.iter().any(|(_, shape)| shape.reach > 1.02), "it swings beyond its place");
        let last = free.last().unwrap().1;
        assert!((last.reach - 1.0).abs() < 0.02 && (last.size - 1.0).abs() < 0.02 && last.band == 0.0, "and ends in it: {last:?}");
        assert!(all.last().unwrap().0 < 1.0, "nobody waits for it");
        // No jumps, also not in the moment in which it comes free.
        assert!(all.windows(2).all(|two| (two[1].1.reach - two[0].1.reach).abs() < 0.13), "{all:?}");
    }

    #[test]
    fn with_less_motion_it_only_grows() {
        let all = all(true);
        assert!(all.windows(2).all(|two| two[1].1.reach >= two[0].1.reach) && all.last().unwrap().0 < CORNER_HOLD);
    }

    #[test]
    fn slips_back_when_it_is_let_go() {
        let from = pulling(0.3, false).unwrap();
        assert_eq!(slipping(from, 0.0), Some(from));
        assert!(slipping(from, 0.1).unwrap().reach < from.reach / 4.0);
        assert_eq!(slipping(from, 0.17), None);
    }

    #[test]
    fn the_taps_come_faster_and_stronger_until_the_orb_is_in_its_place() {
        let taps: Vec<_> = (0..).map_while(tap).collect();
        let gaps: Vec<f64> = taps.windows(2).map(|two| two[1].0 - two[0].0).collect();
        assert!(gaps.windows(2).all(|two| two[1] <= two[0] + 1e-9) && taps.windows(2).all(|two| two[0].1 <= two[1].1), "{gaps:?}");
        assert!(gaps[0] > 0.06 && gaps.last().unwrap() < &0.017, "from single taps to very fast ones: {gaps:?}");
        assert!(taps.iter().filter(|(at, _)| *at > CORNER_HOLD).count() >= 3, "also on the last part of the way");
        assert!((pulling(ARRIVES, false).unwrap().reach - 1.0).abs() < 0.01 && ARRIVES - taps.last().unwrap().0 < FASTEST);
    }
}
