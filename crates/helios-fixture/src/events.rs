//! Writes down every mouse and key event the app takes out of its queue.
use helios_core::Json;
use objc2::{define_class, msg_send, rc::Retained};
use objc2_app_kit::{NSApplication, NSEvent, NSEventMask, NSEventType};
use objc2_core_graphics::{CGEvent, CGEventField};
use objc2_foundation::{NSDate, NSRunLoopMode};
use std::{cell::RefCell, fs::File, io::Write, path::Path};

thread_local!(static FILE: RefCell<Option<File>> = const { RefCell::new(None) });

pub fn write_to(file: &Path) -> std::io::Result<()> {
    let file = File::create(file)?;
    FILE.with(|place| *place.borrow_mut() = Some(file));
    Ok(())
}

define_class!(
    /// Buttons, sliders and lists fetch events themselves while the mouse is held. Those never get to a monitor, but they all
    /// come through here.
    // SAFETY: NSApplication may be subclassed, and this one adds nothing that has to be cleaned up.
    #[unsafe(super(NSApplication))]
    #[name = "HeliosFixtureApplication"]
    pub struct Application;

    impl Application {
        #[unsafe(method_id(nextEventMatchingMask:untilDate:inMode:dequeue:))]
        fn next_event(&self, mask: NSEventMask, until: Option<&NSDate>, mode: &NSRunLoopMode, takes: bool) -> Option<Retained<NSEvent>> {
            // SAFETY: the same question with the same arguments.
            let event: Option<Retained<NSEvent>> =
                unsafe { msg_send![super(self), nextEventMatchingMask: mask, untilDate: until, inMode: mode, dequeue: takes] };
            if takes && let Some(event) = &event {
                note(event);
            }
            event
        }
    }
);

fn name(kind: NSEventType) -> Option<&'static str> {
    Some(match kind {
        NSEventType::LeftMouseDown => "left_down",
        NSEventType::LeftMouseUp => "left_up",
        NSEventType::LeftMouseDragged => "left_dragged",
        NSEventType::RightMouseDown => "right_down",
        NSEventType::RightMouseUp => "right_up",
        NSEventType::RightMouseDragged => "right_dragged",
        NSEventType::OtherMouseDown => "other_down",
        NSEventType::OtherMouseUp => "other_up",
        NSEventType::OtherMouseDragged => "other_dragged",
        NSEventType::MouseMoved => "moved",
        NSEventType::ScrollWheel => "scroll",
        NSEventType::KeyDown => "key_down",
        NSEventType::KeyUp => "key_up",
        NSEventType::FlagsChanged => "modifiers",
        _ => return None,
    })
}

fn note(event: &NSEvent) {
    let Some(line) = describe(event) else { return };
    FILE.with(|file| {
        if let Some(file) = file.borrow_mut().as_mut()
            && let Err(problem) = writeln!(file, "{line}")
        {
            crate::app::give_up("events", &problem);
        }
    });
}

/// `tag` is what the sender has put on the event, 0 for real devices. What was typed is not written down, only which key it
/// was: the password field gets its keys here, too.
fn describe(event: &NSEvent) -> Option<Json> {
    let name = name(event.r#type())?;
    let real = event.CGEvent();
    let place = CGEvent::location(real.as_deref());
    let is_key = matches!(event.r#type(), NSEventType::KeyDown | NSEventType::KeyUp | NSEventType::FlagsChanged);
    let is_button = !is_key && (name.ends_with("_down") || name.ends_with("_up"));
    let members = [
        ("event", Json::text(name)),
        ("tag", Json::Int(CGEvent::integer_value_field(real.as_deref(), CGEventField::EventSourceUserData))),
        ("x", Json::Double(place.x)),
        ("y", Json::Double(place.y)),
        ("key", if is_key { Json::Int(event.keyCode().into()) } else { Json::Null }),
        ("clicks", if is_button { Json::Int(event.clickCount() as i64) } else { Json::Null }),
        ("modifiers", Json::Int(event.modifierFlags().0 as i64)),
        ("at", Json::Double(event.timestamp())),
    ];
    Some(Json::Object(members.map(|(name, value)| (name.to_string(), value)).to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_core_graphics::{CGEventType, CGMouseButton};
    use objc2_foundation::NSPoint;

    /// The events are only made here and sent to nobody.
    #[test]
    fn events_are_described() {
        let described = |event: &CGEvent| {
            CGEvent::set_integer_value_field(Some(event), CGEventField::EventSourceUserData, 77);
            describe(&NSEvent::eventWithCGEvent(event).unwrap()).unwrap()
        };
        let key = described(&CGEvent::new_keyboard_event(None, 36, true).unwrap());
        assert_eq!((key.get("event").and_then(Json::as_str), key.get("tag"), key.get("key")), (Some("key_down"), Some(&Json::Int(77)), Some(&Json::Int(36))));
        let click = CGEvent::new_mouse_event(None, CGEventType::LeftMouseDown, NSPoint::new(12.0, 34.0), CGMouseButton::Left).unwrap();
        let click = described(&click);
        assert_eq!(
            (click.get("event").and_then(Json::as_str), click.get("tag"), click.get("key")),
            (Some("left_down"), Some(&Json::Int(77)), Some(&Json::Null))
        );
        assert_eq!((click.get("x"), click.get("y")), (Some(&Json::Double(12.0)), Some(&Json::Double(34.0))));
    }
}
