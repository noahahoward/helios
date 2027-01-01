//! Interfaces of macOS that are plain C. Names as in Apple's headers.
#![allow(non_upper_case_globals, non_snake_case)]
use std::ffi::c_void;

pub type Ref = *const c_void;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct EventTypeSpec {
    pub class: u32,
    pub kind: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct EventHotKeyID {
    pub signature: u32,
    pub id: u32,
}

pub type EventHandler = extern "C" fn(call: Ref, event: Ref, data: *mut c_void) -> i32;

pub const eventNotHandledErr: i32 = -9874;
pub const kEventClassKeyboard: u32 = u32::from_be_bytes(*b"keyb");
pub const kEventHotKeyPressed: u32 = 5;
pub const kEventHotKeyReleased: u32 = 6;
pub const kEventParamDirectObject: u32 = u32::from_be_bytes(*b"----");
pub const typeEventHotKeyID: u32 = u32::from_be_bytes(*b"hkid");
pub const kEventHotKeyExclusive: u32 = 1;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    pub fn GetEventDispatcherTarget() -> Ref;
    pub fn InstallEventHandler(target: Ref, handler: EventHandler, count: usize, kinds: *const EventTypeSpec, data: *mut c_void, handler_ref: *mut Ref) -> i32;
    pub fn GetEventParameter(event: Ref, name: u32, kind: u32, actual_kind: *mut u32, size: usize, actual_size: *mut usize, data: *mut c_void) -> i32;
    pub fn GetEventKind(event: Ref) -> u32;
    pub fn RegisterEventHotKey(code: u32, modifiers: u32, id: EventHotKeyID, target: Ref, options: u32, key: *mut Ref) -> i32;
    pub fn UnregisterEventHotKey(key: Ref) -> i32;
    pub fn TISCopyCurrentKeyboardLayoutInputSource() -> Ref;
    pub fn TISCopyCurrentASCIICapableKeyboardLayoutInputSource() -> Ref;
    pub fn TISGetInputSourceProperty(source: Ref, key: Ref) -> Ref;
    pub static kTISPropertyUnicodeKeyLayoutData: Ref;
    pub fn LMGetKbdType() -> u8;
    pub fn IsSecureEventInputEnabled() -> u8;
}

pub const kUCKeyActionDisplay: u16 = 3;
pub const kUCKeyTranslateNoDeadKeysMask: u32 = 1;

/// For `MDQueryExecute`: it returns when everything is found.
pub const kMDQuerySynchronous: usize = 1;

#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    pub fn MDQueryCreate(allocator: Ref, question: Ref, values: Ref, sorting: Ref) -> Ref;
    pub fn MDQuerySetSearchScope(query: Ref, folders: Ref, options: u32);
    pub fn MDQuerySetMaxCount(query: Ref, most: isize);
    pub fn MDQueryExecute(query: Ref, options: usize) -> u8;
    pub fn MDQueryGetResultCount(query: Ref) -> isize;
    pub fn MDQueryGetResultAtIndex(query: Ref, place: isize) -> Ref;
    pub fn MDItemCopyAttribute(item: Ref, name: Ref) -> Ref;
    pub static kMDItemPath: Ref;
    pub fn UCKeyTranslate(
        layout: Ref,
        code: u16,
        action: u16,
        modifiers: u32,
        keyboard: u32,
        options: u32,
        dead: *mut u32,
        limit: usize,
        length: *mut usize,
        text: *mut u16,
    ) -> i32;
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    pub fn AXIsProcessTrustedWithOptions(options: Ref) -> bool;
    pub static kAXTrustedCheckOptionPrompt: Ref;
    pub static kAXTrustedCheckOptionTargetBundleIdentifier: Ref;
    pub static kAXTrustedCheckTargetAllApplications: Ref;
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CGPoint {
    pub x: f64,
    pub y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct CGRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    pub fn CGPreflightScreenCaptureAccess() -> bool;
    pub fn CGRequestScreenCaptureAccess() -> bool;
    pub fn CGDisplayBounds(display: u32) -> CGRect;
    pub fn CGMainDisplayID() -> u32;
    pub fn CGGetActiveDisplayList(most: u32, displays: *mut u32, count: *mut u32) -> i32;
    pub fn CGDisplayIsBuiltin(display: u32) -> u32;
    pub fn CGGetDisplaysWithPoint(point: CGPoint, most: u32, displays: *mut u32, count: *mut u32) -> i32;
    pub fn CGSessionCopyCurrentDictionary() -> Ref;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    pub fn CFRelease(value: Ref);
    pub fn CFDataGetBytePtr(data: Ref) -> *const u8;
}

pub const errSecItemNotFound: i32 = -25300;
pub const errSecDuplicateItem: i32 = -25299;

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    pub fn SecItemAdd(attributes: Ref, result: *mut Ref) -> i32;
    pub fn SecItemUpdate(query: Ref, attributes: Ref) -> i32;
    pub fn SecItemCopyMatching(query: Ref, result: *mut Ref) -> i32;
    pub fn SecItemDelete(query: Ref) -> i32;
    pub static kSecClass: Ref;
    pub static kSecClassGenericPassword: Ref;
    pub static kSecAttrService: Ref;
    pub static kSecAttrAccount: Ref;
    pub static kSecValueData: Ref;
    pub static kSecReturnData: Ref;
}

pub const SMAppServiceStatusEnabled: isize = 1;

// Its one class is used by name.
#[link(name = "ServiceManagement", kind = "framework")]
unsafe extern "C" {}

pub const _CS_DARWIN_USER_CACHE_DIR: i32 = 65538;
pub const RUSAGE_INFO_V4: i32 = 4;
pub const F_DUPFD_CLOEXEC: i32 = 67;

/// `rusage_info_v4`: 16 bytes of identifier, then 35 numbers. The eighth of them is what the program holds in memory.
#[repr(C)]
#[derive(Default)]
pub struct RUsageInfo {
    pub uuid: [u8; 16],
    pub before: [u64; 7],
    pub footprint: u64,
    pub after: [u64; 27],
}

unsafe extern "C" {
    pub fn confstr(name: i32, buffer: *mut std::ffi::c_char, length: usize) -> usize;
    pub fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut c_void) -> i32;
    pub fn fcntl(file: i32, command: i32, ...) -> i32;
    pub fn dup2(from: i32, to: i32) -> i32;
}

pub const HOST_VM_INFO64: i32 = 4;

/// `vm_statistics64` up to its first revision, 38 words long. macOS fills as much as the caller has room for.
#[repr(C)]
#[derive(Default)]
pub struct VmStatistics {
    pub free: u32,
    pub active: u32,
    pub inactive: u32,
    pub wire: u32,
    pub counters: [u64; 9],
    pub purgeable: u32,
    pub speculative: u32,
    pub swapping: [u64; 4],
    pub compressor: u32,
    pub throttled: u32,
    pub external: u32,
    pub internal: u32,
    pub uncompressed: u64,
}

/// `struct statfs`, 2168 bytes. Only its beginning is of interest.
#[repr(C)]
pub struct StatFs {
    pub block: u32,
    pub transfer: i32,
    pub blocks: u64,
    pub free: u64,
    pub available: u64,
    pub rest: [u64; 267],
}
impl Default for StatFs {
    fn default() -> Self {
        Self { block: 0, transfer: 0, blocks: 0, free: 0, available: 0, rest: [0; 267] }
    }
}

unsafe extern "C" {
    pub fn sysctlbyname(name: *const std::ffi::c_char, value: *mut c_void, size: *mut usize, new: *mut c_void, new_size: usize) -> i32;
    pub fn mach_host_self() -> u32;
    pub fn host_statistics64(host: u32, flavor: i32, info: *mut c_void, count: *mut u32) -> i32;
    pub fn statfs(path: *const std::ffi::c_char, facts: *mut StatFs) -> i32;
}

#[link(name = "Metal", kind = "framework")]
unsafe extern "C" {
    pub fn MTLCreateSystemDefaultDevice() -> Ref;
}

/// `struct tm` of time.h.
#[repr(C)]
#[derive(Default)]
pub struct Clock {
    pub second: i32,
    pub minute: i32,
    pub hour: i32,
    pub day: i32,
    pub month: i32,
    pub year: i32,
    pub weekday: i32,
    pub day_of_year: i32,
    pub is_summer: i32,
    pub offset: i64,
    pub zone: usize,
}
unsafe extern "C" {
    pub fn localtime_r(time: *const i64, clock: *mut Clock) -> *mut Clock;
}

pub const kAXErrorSuccess: i32 = 0;
pub const kAXErrorInvalidUIElement: i32 = -25202;
pub const kAXErrorCannotComplete: i32 = -25204;
pub const kAXErrorAPIDisabled: i32 = -25211;
pub const kAXValueCGPointType: u32 = 1;
pub const kAXValueCGSizeType: u32 = 2;
pub const kAXValueAXErrorType: u32 = 5;
pub const kAXErrorAttributeUnsupported: i32 = -25205;
pub const kAXErrorFailure: i32 = -25200;
pub const kAXErrorIllegalArgument: i32 = -25201;
pub const kAXErrorNoValue: i32 = -25212;

// Elements are `CFTypeRef`s that may be used from any thread.
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    pub fn AXUIElementCreateApplication(pid: i32) -> Ref;
    pub fn AXUIElementCreateSystemWide() -> Ref;
    pub fn AXUIElementGetTypeID() -> usize;
    pub fn AXUIElementGetPid(element: Ref, pid: *mut i32) -> i32;
    pub fn AXUIElementSetMessagingTimeout(element: Ref, seconds: f32) -> i32;
    pub fn AXUIElementCopyMultipleAttributeValues(element: Ref, names: Ref, options: u32, values: *mut Ref) -> i32;
    pub fn AXUIElementCopyParameterizedAttributeValue(element: *const c_void, attribute: *const c_void, with: *const c_void, value: *mut *const c_void) -> i32;
    pub fn AXUIElementCopyAttributeValues(element: Ref, name: Ref, first: isize, most: isize, values: *mut Ref) -> i32;
    pub fn AXUIElementGetAttributeValueCount(element: Ref, name: Ref, count: *mut isize) -> i32;
    pub fn AXUIElementCopyActionNames(element: Ref, names: *mut Ref) -> i32;
    #[cfg(debug_assertions)]
    pub fn AXUIElementCopyAttributeNames(element: Ref, names: *mut Ref) -> i32;
    pub fn AXUIElementPerformAction(element: Ref, name: Ref) -> i32;
    pub fn AXUIElementSetAttributeValue(element: Ref, name: Ref, value: Ref) -> i32;
    pub fn AXUIElementCopyElementAtPosition(app: Ref, x: f32, y: f32, element: *mut Ref) -> i32;
    pub fn AXValueGetTypeID() -> usize;
    pub fn AXValueGetValue(value: Ref, kind: u32, into: *mut c_void) -> bool;
    pub fn AXValueCreate(kind: u32, from: *const c_void) -> Ref;
    pub fn CFGetTypeID(value: Ref) -> usize;
}

pub const kCVPixelFormatType_32BGRA: u32 = u32::from_be_bytes(*b"BGRA");
pub const kCVPixelBufferLock_ReadOnly: u64 = 1;

/// A time as media count it: `value` parts, of which `timescale` make a second. Valid with the first flag.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CMTime {
    pub value: i64,
    pub timescale: i32,
    pub flags: u32,
    pub epoch: i64,
}
// SAFETY: the same members in the same order as in the header.
unsafe impl objc2::Encode for CMTime {
    const ENCODING: objc2::Encoding = objc2::Encoding::Struct("?", &[i64::ENCODING, i32::ENCODING, u32::ENCODING, i64::ENCODING]);
}

#[link(name = "CoreMedia", kind = "framework")]
unsafe extern "C" {
    pub fn CMSampleBufferGetImageBuffer(sample: Ref) -> Ref;
    pub fn CMSampleBufferGetSampleAttachmentsArray(sample: Ref, create: u8) -> Ref;
    pub fn CMSampleBufferGetDataBuffer(sample: Ref) -> Ref;
    pub fn CMSampleBufferGetFormatDescription(sample: Ref) -> Ref;
    pub fn CMAudioFormatDescriptionGetStreamBasicDescription(description: Ref) -> *const AudioFormat;
    pub fn CMBlockBufferGetDataLength(block: Ref) -> usize;
    pub fn CMBlockBufferCopyDataBytes(block: Ref, from: usize, length: usize, into: *mut c_void) -> i32;
}

pub const kAudioFormatLinearPCM: u32 = u32::from_be_bytes(*b"lpcm");
pub const kAudioFormatFlagIsFloat: u32 = 1;
pub const kAudioFormatFlagIsBigEndian: u32 = 2;
pub const kAudioFormatFlagIsNonInterleaved: u32 = 32;

/// `AudioStreamBasicDescription`: how sound lies in memory.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct AudioFormat {
    pub rate: f64,
    pub id: u32,
    pub flags: u32,
    pub bytes_per_packet: u32,
    pub frames_per_packet: u32,
    pub bytes_per_frame: u32,
    pub channels: u32,
    pub bits: u32,
    pub reserved: u32,
}
#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {
    /// A CFString.
    pub static kCVPixelBufferPixelFormatTypeKey: Ref;
    pub fn CVPixelBufferLockBaseAddress(buffer: Ref, flags: u64) -> i32;
    pub fn CVPixelBufferUnlockBaseAddress(buffer: Ref, flags: u64) -> i32;
    pub fn CVPixelBufferGetBaseAddress(buffer: Ref) -> *mut u8;
    pub fn CVPixelBufferGetBytesPerRow(buffer: Ref) -> usize;
    pub fn CVPixelBufferGetWidth(buffer: Ref) -> usize;
    pub fn CVPixelBufferGetHeight(buffer: Ref) -> usize;
    pub fn CVPixelBufferGetPixelFormatType(buffer: Ref) -> u32;
}

#[repr(C)]
#[derive(Default)]
pub struct TimeVal {
    pub seconds: i64,
    pub micros: i32,
}
/// `struct rusage`. Only its beginning is of interest: the time spent in the program and in the system for it.
#[repr(C)]
#[derive(Default)]
pub struct RUsage {
    pub user: TimeVal,
    pub system: TimeVal,
    pub rest: [i64; 14],
}
unsafe extern "C" {
    pub fn getrusage(who: i32, usage: *mut RUsage) -> i32;
}

/// For `open`: fails at a link, and does not wait for a pipe.
pub const O_NOFOLLOW: i32 = 0x100;
pub const O_NONBLOCK: i32 = 0x4;
/// For `renamex_np`: fails if something has the new name.
pub const RENAME_EXCL: u32 = 4;
/// For `clonefile`: a link is copied as a link.
pub const CLONE_NOFOLLOW: u32 = 1;

unsafe extern "C" {
    pub fn renamex_np(from: *const std::ffi::c_char, to: *const std::ffi::c_char, flags: u32) -> i32;
    pub fn clonefile(from: *const std::ffi::c_char, to: *const std::ffi::c_char, flags: u32) -> i32;
}
