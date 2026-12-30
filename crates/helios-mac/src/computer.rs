//! How much memory and disk there is.
use crate::ffi::*;
use helios_platform::{Computer, Memory};
use objc2::{msg_send, rc::Retained, runtime::AnyObject};
use std::{ffi::CString, os::unix::ffi::OsStrExt, path::Path, sync::OnceLock};

#[derive(Clone, Copy, Default)]
pub struct MacComputer;

fn number(name: &std::ffi::CStr) -> u64 {
    let (mut value, mut size) = (0u64, size_of::<u64>());
    // SAFETY: the value has room for what is asked, and its size is handed in.
    let status = unsafe { sysctlbyname(name.as_ptr(), (&raw mut value).cast(), &raw mut size, std::ptr::null_mut(), 0) };
    if status == 0 { value } else { 0 }
}

/// What Metal recommends as the most. It never changes while the computer runs.
fn graphics() -> u64 {
    static LIMIT: OnceLock<u64> = OnceLock::new();
    *LIMIT.get_or_init(|| {
        // SAFETY: gives a device that belongs to us, or nothing. The property is a plain number.
        unsafe {
            let device: Option<Retained<AnyObject>> = Retained::from_raw(MTLCreateSystemDefaultDevice().cast_mut().cast());
            device.map_or(0, |device| msg_send![&*device, recommendedMaxWorkingSetSize])
        }
    })
}

impl Computer for MacComputer {
    fn memory(&self) -> Memory {
        let mut pages = VmStatistics::default();
        let mut count = (size_of::<VmStatistics>() / size_of::<i32>()) as u32;
        // SAFETY: the structure has the layout of the header, and `count` says how large it is.
        let status = unsafe { host_statistics64(mach_host_self(), HOST_VM_INFO64, (&raw mut pages).cast(), &raw mut count) };
        let physical = number(c"hw.memsize");
        let held = u64::from(pages.wire) + u64::from(pages.internal) + u64::from(pages.compressor);
        let used = if status == 0 { held.saturating_sub(pages.purgeable.into()) * number(c"hw.pagesize") } else { physical };
        Memory { physical, used: used.min(physical), graphics: graphics() }
    }

    fn free_disk(&self, folder: &Path) -> u64 {
        // The folder may not exist yet. One of those around it does.
        for folder in folder.ancestors() {
            let Ok(path) = CString::new(folder.as_os_str().as_bytes()) else { return 0 };
            let mut facts = StatFs::default();
            // SAFETY: the path ends with a zero, and the structure is as large as the header says.
            if unsafe { statfs(path.as_ptr(), &raw mut facts) } == 0 {
                return facts.available.saturating_mul(facts.block.into());
            }
        }
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Compared with what the system's own tools say.
    #[test]
    fn agrees_with_the_system() {
        assert_eq!((size_of::<VmStatistics>(), size_of::<StatFs>()), (38 * 4, 2168), "as in the headers");
        let memory = MacComputer.memory();
        let gb = 1 << 30;
        assert!(memory.physical >= 8 * gb && memory.used > gb && memory.used < memory.physical, "{memory:?}");
        assert!(memory.graphics > memory.physical / 2 && memory.graphics <= memory.physical, "{memory:?}");
        let said = std::process::Command::new("/bin/df").args(["-k", "/System/Volumes/Data"]).output().unwrap();
        let said = String::from_utf8(said.stdout).unwrap();
        let free: u64 = said.lines().nth(1).unwrap().split_whitespace().nth(3).unwrap().parse::<u64>().unwrap() * 1024;
        let mine = MacComputer.free_disk(&std::env::home_dir().unwrap().join("no/such/folder"));
        assert!(mine.abs_diff(free) < 2 * gb, "{mine} and {free}");
    }
}
