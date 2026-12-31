//! Reminders and calendar entries through EventKit of macOS. Nothing here asks for the permission except `ask`.
use crate::text;
use block2::RcBlock;
use helios_platform::{
    Moment,
    diary::{Access, Diary, DiaryProblem, Entry, Kind},
    when::When,
};
use objc2::{
    class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{AnyObject, Bool},
};
use objc2_foundation::{NSCalendar, NSCalendarIdentifierGregorian, NSCalendarUnit, NSDate, NSDateComponents, NSError, NSString};

#[link(name = "EventKit", kind = "framework")]
unsafe extern "C" {
    /// Only asked for so that the system loads EventKit.
    static EKEventStoreChangedNotification: &'static NSString;
}

/// `EKSpanThisEvent`.
const THIS_EVENT: isize = 0;

#[derive(Clone, Copy, Default)]
pub struct MacDiary;

/// `EKEntityType`.
fn entity(kind: Kind) -> usize {
    match kind {
        Kind::Event => 0,
        Kind::Reminder => 1,
    }
}

/// `EKAuthorizationStatus`. Who may only add cannot read back, so that does not count.
fn access_of(status: isize) -> Access {
    match status {
        0 => Access::NotAsked,
        3 => Access::Allowed,
        _ => Access::Denied,
    }
}

/// The calendar of `Moment`, whatever the user has set. EventKit takes no other for the parts of a date.
fn gregorian() -> Retained<NSCalendar> {
    // SAFETY: a constant of Foundation, which knows this calendar on every Mac.
    let name = unsafe { NSCalendarIdentifierGregorian };
    NSCalendar::calendarWithIdentifier(name).expect("the Gregorian calendar")
}

fn components(when: When) -> Retained<NSDateComponents> {
    let Moment { year, month, day, hour, minute, .. } = when.moment;
    let parts = NSDateComponents::new();
    parts.setCalendar(Some(&gregorian()));
    parts.setYear(year as isize);
    parts.setMonth(month.into());
    parts.setDay(day.into());
    if when.has_time {
        parts.setHour(hour.into());
        parts.setMinute(minute.into());
    }
    parts
}

/// What the parts say. None if they name no day.
fn when_of(parts: &NSDateComponents) -> Option<When> {
    // The system says "undefined" with the largest number.
    let small = |number: isize| u8::try_from(number).ok();
    let (year, month, day) = (i32::try_from(parts.year()).ok()?, small(parts.month())?, small(parts.day())?);
    let time = small(parts.hour()).zip(small(parts.minute()));
    let (hour, minute) = time.unwrap_or_default();
    let calendar = gregorian();
    let weekday = calendar.dateFromComponents(parts).map_or(0, |date| calendar.component_fromDate(NSCalendarUnit::Weekday, &date) - 1);
    let weekday = small(weekday).unwrap_or(0);
    Some(When { moment: Moment { year, month, day, weekday, hour, minute }, has_time: time.is_some() })
}

fn failed(problem: &NSError) -> DiaryProblem {
    DiaryProblem::Failed(problem.localizedDescription().to_string())
}

/// A store to work with, only if it is allowed already. Making one shows nothing, but it is not made without need.
fn store(kind: Kind) -> Result<Retained<AnyObject>, DiaryProblem> {
    let access = MacDiary.access(kind);
    if access != Access::Allowed {
        return Err(DiaryProblem::NotAllowed(access));
    }
    // SAFETY: `new` of EKEventStore.
    Ok(unsafe { msg_send![class!(EKEventStore), new] })
}

fn title_of(title: &str) -> Result<Retained<NSString>, DiaryProblem> {
    let title = title.trim();
    if title.is_empty() { Err(DiaryProblem::NoTitle) } else { Ok(text(title)) }
}

impl Diary for MacDiary {
    fn access(&self, kind: Kind) -> Access {
        // SAFETY: loading the framework needs a use of it, and the method takes and gives plain numbers.
        unsafe {
            std::hint::black_box(EKEventStoreChangedNotification);
            let status: isize = msg_send![class!(EKEventStore), authorizationStatusForEntityType: entity(kind)];
            access_of(status)
        }
    }

    fn ask(&self, kind: Kind, done: Box<dyn Fn(bool) + Send + Sync>) {
        // SAFETY: both methods take a block of this kind. The store lives as long as the block, which holds it.
        unsafe {
            std::hint::black_box(EKEventStoreChangedNotification);
            let store: Retained<AnyObject> = msg_send![class!(EKEventStore), new];
            let held = store.clone();
            let block = RcBlock::new(move |granted: Bool, _: *mut NSError| {
                let _held = &held;
                done(granted.as_bool());
            });
            match kind {
                Kind::Event => msg_send![&*store, requestFullAccessToEventsWithCompletion: &*block],
                Kind::Reminder => msg_send![&*store, requestFullAccessToRemindersWithCompletion: &*block],
            }
        }
    }

    fn add_reminder(&self, title: &str, due: Option<When>) -> Result<String, DiaryProblem> {
        let title = title_of(title)?;
        autoreleasepool(|_| {
            let store = store(Kind::Reminder)?;
            // SAFETY: the signatures are those of EKReminder, EKAlarm and EKEventStore.
            unsafe {
                let list: Option<Retained<AnyObject>> = msg_send![&*store, defaultCalendarForNewReminders];
                let list = list.ok_or(DiaryProblem::NoList)?;
                let reminder: Retained<AnyObject> = msg_send![class!(EKReminder), reminderWithEventStore: &*store];
                let () = msg_send![&*reminder, setTitle: &*title];
                let () = msg_send![&*reminder, setCalendar: &*list];
                if let Some(due) = due {
                    let parts = components(due);
                    let () = msg_send![&*reminder, setDueDateComponents: &*parts];
                    // A date alone rings nowhere. With a time there is to be a notice.
                    if due.has_time
                        && let Some(date) = gregorian().dateFromComponents(&parts)
                    {
                        let alarm: Retained<AnyObject> = msg_send![class!(EKAlarm), alarmWithAbsoluteDate: &*date];
                        let () = msg_send![&*reminder, addAlarm: &*alarm];
                    }
                }
                let saved: Result<(), Retained<NSError>> = msg_send![&*store, saveReminder: &*reminder, commit: true, error: _];
                saved.map_err(|problem| failed(&problem))?;
                let identifier: Retained<NSString> = msg_send![&*reminder, calendarItemIdentifier];
                Ok(identifier.to_string())
            }
        })
    }

    fn reminder(&self, identifier: &str) -> Result<Option<Entry>, DiaryProblem> {
        autoreleasepool(|_| {
            let store = store(Kind::Reminder)?;
            // SAFETY: the signatures are those of EKEventStore and EKReminder, and the kind is looked at before it is used.
            unsafe {
                let item: Option<Retained<AnyObject>> = msg_send![&*store, calendarItemWithIdentifier: &*text(identifier)];
                let Some(item) = item else { return Ok(None) };
                let is_one: bool = msg_send![&*item, isKindOfClass: class!(EKReminder)];
                if !is_one {
                    return Ok(None);
                }
                let title: Option<Retained<NSString>> = msg_send![&*item, title];
                let parts: Option<Retained<NSDateComponents>> = msg_send![&*item, dueDateComponents];
                Ok(Some(Entry { title: title.map(|title| title.to_string()).unwrap_or_default(), when: parts.and_then(|parts| when_of(&parts)) }))
            }
        })
    }

    fn add_event(&self, title: &str, start: When, minutes: u32) -> Result<String, DiaryProblem> {
        let title = title_of(title)?;
        autoreleasepool(|_| {
            let store = store(Kind::Event)?;
            let from = gregorian().dateFromComponents(&components(start)).ok_or(DiaryProblem::NoTime)?;
            let seconds = if start.has_time { f64::from(minutes.max(1)) * 60.0 } else { 0.0 };
            let to: Retained<NSDate> = from.dateByAddingTimeInterval(seconds);
            // SAFETY: the signatures are those of EKEvent and EKEventStore.
            unsafe {
                let calendar: Option<Retained<AnyObject>> = msg_send![&*store, defaultCalendarForNewEvents];
                let calendar = calendar.ok_or(DiaryProblem::NoList)?;
                let event: Retained<AnyObject> = msg_send![class!(EKEvent), eventWithEventStore: &*store];
                let () = msg_send![&*event, setTitle: &*title];
                let () = msg_send![&*event, setCalendar: &*calendar];
                let () = msg_send![&*event, setAllDay: !start.has_time];
                let () = msg_send![&*event, setStartDate: &*from];
                let () = msg_send![&*event, setEndDate: &*to];
                let saved: Result<(), Retained<NSError>> = msg_send![&*store, saveEvent: &*event, span: THIS_EVENT, error: _];
                saved.map_err(|problem| failed(&problem))?;
                let identifier: Option<Retained<NSString>> = msg_send![&*event, eventIdentifier];
                identifier.map(|identifier| identifier.to_string()).ok_or_else(|| DiaryProblem::Failed("it has no identifier".into()))
            }
        })
    }

    fn event(&self, identifier: &str) -> Result<Option<Entry>, DiaryProblem> {
        autoreleasepool(|_| {
            let store = store(Kind::Event)?;
            // SAFETY: the signatures are those of EKEventStore and EKEvent.
            unsafe {
                let event: Option<Retained<AnyObject>> = msg_send![&*store, eventWithIdentifier: &*text(identifier)];
                let Some(event) = event else { return Ok(None) };
                let title: Option<Retained<NSString>> = msg_send![&*event, title];
                let start: Option<Retained<NSDate>> = msg_send![&*event, startDate];
                let all_day: bool = msg_send![&*event, isAllDay];
                let when = start.map(|start| {
                    let moment = crate::computer::moment(std::time::UNIX_EPOCH + std::time::Duration::from_secs_f64(start.timeIntervalSince1970().max(0.0)));
                    let moment = if all_day { Moment { hour: 0, minute: 0, ..moment } } else { moment };
                    When { moment, has_time: !all_day }
                });
                Ok(Some(Entry { title: title.map(|title| title.to_string()).unwrap_or_default(), when }))
            }
        })
    }
}

/// Only what needs no store: nothing here may make the system ask the user anything.
#[cfg(test)]
mod tests {
    use super::*;
    use objc2::{runtime::AnyClass, sel};

    #[test]
    fn a_time_goes_into_parts_and_back() {
        let moment = Moment { year: 2027, month: 1, day: 1, weekday: 5, hour: 9, minute: 30 };
        let timed = When { moment, has_time: true };
        assert_eq!(when_of(&components(timed)), Some(timed));
        let day = When { moment: Moment { hour: 0, minute: 0, ..moment }, has_time: false };
        assert_eq!(when_of(&components(day)), Some(day));
        assert_eq!(when_of(&NSDateComponents::new()), None);
    }

    /// Looks the classes up and what is called on them. Nothing is made and nothing is asked.
    #[test]
    fn the_system_has_what_is_called() {
        // SAFETY: only reads a constant, so that the framework is loaded.
        std::hint::black_box(unsafe { EKEventStoreChangedNotification });
        let class = |name| AnyClass::get(name).expect("EventKit is there");
        let store = class(c"EKEventStore");
        for selector in [
            sel!(requestFullAccessToEventsWithCompletion:),
            sel!(requestFullAccessToRemindersWithCompletion:),
            sel!(defaultCalendarForNewReminders),
            sel!(defaultCalendarForNewEvents),
            sel!(saveReminder:commit:error:),
            sel!(saveEvent:span:error:),
            sel!(calendarItemWithIdentifier:),
            sel!(eventWithIdentifier:),
        ] {
            assert!(store.instance_method(selector).is_some(), "{selector:?}");
        }
        assert!(store.class_method(sel!(authorizationStatusForEntityType:)).is_some());
        assert!(class(c"EKReminder").class_method(sel!(reminderWithEventStore:)).is_some());
        assert!(class(c"EKEvent").class_method(sel!(eventWithEventStore:)).is_some());
        assert!(class(c"EKAlarm").class_method(sel!(alarmWithAbsoluteDate:)).is_some());
    }

    #[test]
    fn only_full_access_counts() {
        assert_eq!([0, 1, 2, 3, 4].map(access_of), [Access::NotAsked, Access::Denied, Access::Denied, Access::Allowed, Access::Denied]);
    }
}
