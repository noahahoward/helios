//! Keys for outside servers, in the user's keychain.
#![allow(non_upper_case_globals)]
use crate::{ffi::*, text};
use helios_core::{ErrorCode, Problem, Result};
use helios_platform::Secrets;
use objc2::{
    Message,
    rc::{Retained, autoreleasepool},
    runtime::AnyObject,
};
use objc2_foundation::{NSData, NSDictionary, NSNumber, NSString};
use std::{
    ptr,
    sync::{Mutex, MutexGuard},
};

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecKeychainGetUserInteractionAllowed(allowed: *mut u8) -> i32;
    fn SecKeychainSetUserInteractionAllowed(allowed: u8) -> i32;
}

/// Whether the keychain may ask the user counts for the whole program, so only one call runs at a time.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn alone() -> MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// Runs `action` while the keychain may not ask the user anything. None if that cannot be made sure of.
fn quietly<T>(action: impl FnOnce() -> T) -> Option<T> {
    let _alone = alone();
    let mut was = 1;
    // SAFETY: only read and set a switch.
    if unsafe { SecKeychainGetUserInteractionAllowed(&raw mut was) } != 0 || unsafe { SecKeychainSetUserInteractionAllowed(0) } != 0 {
        return None;
    }
    let done = action();
    // SAFETY: as above.
    unsafe { SecKeychainSetUserInteractionAllowed(was) };
    Some(done)
}

/// `service` names the group of entries, so tests do not touch the real ones.
pub struct Keychain {
    service: String,
}

impl Keychain {
    pub fn new(service: impl Into<String>) -> Self {
        Self { service: service.into() }
    }

    /// Runs `action` with a dictionary of the entry's name and what else is given.
    fn with(&self, name: &str, more: Vec<(Ref, Retained<AnyObject>)>, action: impl FnOnce(Ref) -> i32) -> i32 {
        autoreleasepool(|_| {
            // SAFETY: the constants of the Security framework are strings that live as long as the program.
            unsafe {
                let mut entries = vec![
                    (kSecClass, (&*kSecClassGenericPassword.cast::<NSString>()).retain().into()),
                    (kSecAttrService, text(&self.service).into()),
                    (kSecAttrAccount, text(name).into()),
                ];
                entries.extend(more);
                action(Retained::as_ptr(&dictionary(entries)).cast())
            }
        })
    }
}

/// SAFETY: every key has to be a string that lives as long as the program.
unsafe fn dictionary(entries: Vec<(Ref, Retained<AnyObject>)>) -> Retained<NSDictionary<NSString, AnyObject>> {
    let (keys, values): (Vec<_>, Vec<_>) = entries.into_iter().map(|(key, value)| (unsafe { &*key.cast::<NSString>() }, value)).unzip();
    NSDictionary::from_retained_objects(&keys, &values)
}

fn done(status: i32) -> Result<()> {
    if status == 0 { Ok(()) } else { Err(Problem::new(ErrorCode::Unsupported).because(status)) }
}

fn no_quiet() -> Problem {
    Problem::new(ErrorCode::Unsupported).because("the keychain could not be told to stay quiet")
}

impl Keychain {
    fn write(&self, name: &str, secret: &str) -> Result<()> {
        let value = || (unsafe { kSecValueData }, NSData::with_bytes(secret.as_bytes()).into());
        // SAFETY: the dictionaries live during the calls, and no result is asked for.
        let added = self.with(name, vec![value()], |entry| unsafe { SecItemAdd(entry, ptr::null_mut()) });
        if added != errSecDuplicateItem {
            return done(added);
        }
        done(self.with(name, vec![], |entry| unsafe { SecItemUpdate(entry, Retained::as_ptr(&dictionary(vec![value()])).cast()) }))
    }

    fn read(&self, name: &str) -> Result<Option<String>> {
        let mut found: Ref = ptr::null();
        let wish = (unsafe { kSecReturnData }, NSNumber::new_bool(true).into());
        // SAFETY: with kSecReturnData the result is data that belongs to us.
        let status = self.with(name, vec![wish], |entry| unsafe { SecItemCopyMatching(entry, &mut found) });
        if status == errSecItemNotFound {
            return Ok(None);
        }
        done(status)?;
        let data = unsafe { Retained::from_raw(found.cast_mut().cast::<NSData>()) };
        Ok(data.and_then(|data| String::from_utf8(data.to_vec()).ok()))
    }
}

impl Secrets for Keychain {
    fn save(&self, name: &str, secret: &str) -> Result<()> {
        let _alone = alone();
        self.write(name, secret)
    }

    fn load(&self, name: &str) -> Result<Option<String>> {
        let _alone = alone();
        self.read(name)
    }

    fn load_quietly(&self, name: &str) -> Result<Option<String>> {
        quietly(|| self.read(name)).unwrap_or_else(|| Err(no_quiet()))
    }

    fn save_quietly(&self, name: &str, secret: &str) -> Result<()> {
        quietly(|| self.write(name, secret)).unwrap_or_else(|| Err(no_quiet()))
    }

    fn delete(&self, name: &str) -> Result<()> {
        let _alone = alone();
        // SAFETY: the dictionary lives during the call.
        match self.with(name, vec![], |entry| unsafe { SecItemDelete(entry) }) {
            errSecItemNotFound => Ok(()),
            status => done(status),
        }
    }
}
