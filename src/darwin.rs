//! Narrow bindings to public Mach, CoreFoundation, IOPowerSources and IOPMLib APIs.
#![deny(unsafe_op_in_unsafe_fn)]
use arkies::system::{
    counter_delta, cpu_load, percent, AwakeDuration, AwakeMode, Battery, CpuLoad, Power, Ram,
};
use std::{
    collections::HashMap,
    ffi::{c_char, c_void, CStr},
    mem::{size_of, size_of_val},
    ptr::{null, null_mut},
    time::{Duration, Instant, SystemTime},
};

type Cf = *const c_void;
#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(object: Cf);
    fn CFStringCreateWithCString(alloc: Cf, value: *const c_char, encoding: u32) -> Cf;
    fn CFEqual(a: Cf, b: Cf) -> u8;
    fn CFArrayGetCount(list: Cf) -> isize;
    fn CFArrayGetValueAtIndex(list: Cf, index: isize) -> Cf;
    fn CFDictionaryGetValue(dict: Cf, key: Cf) -> Cf;
    fn CFGetTypeID(value: Cf) -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFNumberGetValue(value: Cf, kind: isize, out: *mut c_void) -> u8;
    fn CFDictionaryGetTypeID() -> usize;
    fn CFBooleanGetTypeID() -> usize;
    fn CFBooleanGetValue(value: Cf) -> u8;
}
#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGWindowListCopyWindowInfo(options: u32, relative_to: u32) -> Cf;
}
#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOPSCopyPowerSourcesInfo() -> Cf;
    fn IOPSCopyPowerSourcesList(blob: Cf) -> Cf;
    fn IOPSGetPowerSourceDescription(blob: Cf, source: Cf) -> Cf;
    fn IOPMAssertionCreateWithDescription(
        kind: Cf,
        name: Cf,
        details: Cf,
        reason: Cf,
        bundle: Cf,
        timeout: f64,
        action: Cf,
        id: *mut u32,
    ) -> i32;
    fn IOPMAssertionRelease(id: u32) -> i32;
    fn IOPMAssertionCopyProperties(id: u32) -> Cf;
    fn IOServiceMatching(name: *const c_char) -> Cf;
    fn IOServiceGetMatchingServices(port: u32, matching: Cf, iterator: *mut u32) -> i32;
    fn IOIteratorNext(iterator: u32) -> u32;
    fn IOObjectRelease(object: u32) -> i32;
    fn IORegistryEntryCreateCFProperty(entry: u32, key: Cf, alloc: Cf, options: u32) -> Cf;
}
extern "C" {
    fn mach_host_self() -> u32;
    static mach_task_self_: u32;
    fn mach_port_deallocate(task: u32, name: u32) -> i32;
    fn host_statistics(host: u32, flavor: i32, out: *mut i32, count: *mut u32) -> i32;
    fn host_statistics64(host: u32, flavor: i32, out: *mut i32, count: *mut u32) -> i32;
    fn host_page_size(host: u32, size: *mut usize) -> i32;
    fn host_processor_info(
        host: u32,
        flavor: i32,
        cpus: *mut u32,
        info: *mut *mut u32,
        count: *mut u32,
    ) -> i32;
    fn vm_deallocate(task: u32, address: usize, size: usize) -> i32;
    fn mach_timebase_info(info: *mut [u32; 2]) -> i32;
    fn sysctlbyname(
        name: *const c_char,
        out: *mut c_void,
        size: *mut usize,
        new: *const c_void,
        new_size: usize,
    ) -> i32;
    fn getloadavg(out: *mut f64, count: i32) -> i32;
    fn getifaddrs(list: *mut *mut IfAddrs) -> i32;
    fn freeifaddrs(list: *mut IfAddrs);
    fn proc_listallpids(buffer: *mut c_void, size: i32) -> i32;
    fn proc_name(pid: i32, buffer: *mut c_void, size: u32) -> i32;
    fn proc_pid_rusage(pid: i32, flavor: i32, out: *mut c_void) -> i32;
}

#[repr(C)]
struct IfAddrs {
    next: *mut IfAddrs,
    name: *const c_char,
    flags: u32,
    addr: *const u8,
    netmask: *const u8,
    destination: *const u8,
    data: *const u32,
}

struct OwnedCf(Cf);
impl OwnedCf {
    // Callers only pass a +1 CoreFoundation result.
    fn new(value: Cf) -> Option<Self> {
        if value.is_null() {
            None
        } else {
            Some(Self(value))
        }
    }
}
impl Drop for OwnedCf {
    fn drop(&mut self) {
        unsafe {
            CFRelease(self.0);
        }
    }
}
fn key(value: &CStr) -> Option<OwnedCf> {
    // 0x08000100 is kCFStringEncodingUTF8.
    OwnedCf::new(unsafe { CFStringCreateWithCString(null(), value.as_ptr(), 0x0800_0100) })
}
fn number(value: Cf) -> Option<u64> {
    if value.is_null() {
        return None;
    }
    let mut n = 0_i64;
    // kCFNumberSInt64Type = 4. Getter is valid only for a CFNumber.
    unsafe {
        if CFGetTypeID(value) != CFNumberGetTypeID()
            || CFNumberGetValue(value, 4, (&mut n as *mut i64).cast()) == 0
        {
            return None;
        }
    }
    u64::try_from(n).ok()
}

fn boolean(value: Cf) -> bool {
    !value.is_null()
        && unsafe { CFGetTypeID(value) == CFBooleanGetTypeID() && CFBooleanGetValue(value) != 0 }
}

/// Calls `visit` with one named property of every registered service.
fn each_service(service: &CStr, property: &CStr, mut visit: impl FnMut(Cf)) {
    let Some(property) = key(property) else {
        return;
    };
    unsafe {
        let matching = IOServiceMatching(service.as_ptr());
        let mut iterator = 0;
        // The call consumes `matching`. Port 0 is the default main port.
        if matching.is_null() || IOServiceGetMatchingServices(0, matching, &mut iterator) != 0 {
            return;
        }
        loop {
            let entry = IOIteratorNext(iterator);
            if entry == 0 {
                break;
            }
            if let Some(value) = OwnedCf::new(IORegistryEntryCreateCFProperty(
                entry, property.0, null(), 0,
            )) {
                visit(value.0);
            }
            IOObjectRelease(entry);
        }
        IOObjectRelease(iterator);
    }
}
fn entry_number(dict: Cf, name: &CStr) -> Option<u64> {
    let name = key(name)?;
    unsafe {
        if CFGetTypeID(dict) != CFDictionaryGetTypeID() {
            return None;
        }
        number(CFDictionaryGetValue(dict, name.0))
    }
}

pub fn gpu() -> Option<u8> {
    let mut busiest = None;
    each_service(c"IOAccelerator", c"PerformanceStatistics", |stats| {
        let used = entry_number(stats, c"Device Utilization %").map(|n| n.min(100) as u8);
        busiest = busiest.max(used);
    });
    busiest
}

/// Total bytes read and written by all storage drivers.
pub fn disk_bytes() -> Option<(u64, u64)> {
    let mut total = None;
    each_service(c"IOBlockStorageDriver", c"Statistics", |stats| {
        if let (Some(r), Some(w)) = (
            entry_number(stats, c"Bytes (Read)"),
            entry_number(stats, c"Bytes (Write)"),
        ) {
            let (read, written) = total.unwrap_or((0_u64, 0_u64));
            total = Some((read.saturating_add(r), written.saturating_add(w)));
        }
    });
    total
}

pub fn battery_cycles() -> Option<u64> {
    let mut cycles = None;
    each_service(c"AppleSmartBattery", c"CycleCount", |n| cycles = number(n));
    cycles
}

fn sysctl<T: Default>(name: &CStr) -> Option<T> {
    let mut value = T::default();
    let mut size = size_of::<T>();
    let status = unsafe {
        sysctlbyname(
            name.as_ptr(),
            (&mut value as *mut T).cast(),
            &mut size,
            null(),
            0,
        )
    };
    (status == 0 && size == size_of::<T>()).then_some(value)
}
/// Swap bytes in use. struct xsw_usage: total, available, used, page size and flag.
pub fn swap_used() -> Option<u64> {
    sysctl::<[u64; 4]>(c"vm.swapusage").map(|s| s[2])
}
pub fn memory_pressure() -> Option<&'static str> {
    match sysctl::<i32>(c"kern.memorystatus_vm_pressure_level")? {
        1 => Some("Normal"),
        2 => Some("Warning"),
        4 => Some("Critical"),
        _ => None,
    }
}
pub fn load_average() -> Option<[f64; 3]> {
    let mut load = [0.0; 3];
    (unsafe { getloadavg(load.as_mut_ptr(), 3) } == 3).then_some(load)
}

/// Is any app menu open? Reads only window levels, which need no permission.
pub fn menu_is_open() -> bool {
    const POP_UP_MENU_LEVEL: u64 = 101;
    let Some(layer) = key(c"kCGWindowLayer") else {
        return false;
    };
    // On-screen windows only (1), without desktop elements (16).
    let Some(list) = OwnedCf::new(unsafe { CGWindowListCopyWindowInfo(1 | 16, 0) }) else {
        return false;
    };
    unsafe {
        (0..CFArrayGetCount(list.0)).any(|i| {
            let window = CFArrayGetValueAtIndex(list.0, i);
            number(CFDictionaryGetValue(window, layer.0)) == Some(POP_UP_MENU_LEVEL)
        })
    }
}

/// The left edge and width of every menu bar item, on all displays. Like the
/// levels above, window bounds need no permission; names would.
pub fn menu_bar_items() -> Vec<(f64, f64)> {
    const STATUS_ITEM_LEVEL: u64 = 25;
    const DOUBLE: isize = 13;
    const TALLEST: f64 = 60.0;
    let keys = [c"kCGWindowLayer", c"kCGWindowBounds", c"X", c"Width", c"Height"].map(key);
    let [Some(layer), Some(bounds), Some(x), Some(width), Some(height)] = keys else {
        return Vec::new();
    };
    let Some(list) = OwnedCf::new(unsafe { CGWindowListCopyWindowInfo(0, 0) }) else {
        return Vec::new();
    };
    unsafe {
        let value = |dict: Cf, key: &OwnedCf| {
            let found = CFDictionaryGetValue(dict, key.0);
            let mut out = 0.0_f64;
            let ok = !found.is_null()
                && CFGetTypeID(found) == CFNumberGetTypeID()
                && CFNumberGetValue(found, DOUBLE, (&raw mut out).cast()) != 0;
            ok.then_some(out)
        };
        (0..CFArrayGetCount(list.0))
            .filter_map(|i| {
                let window = CFArrayGetValueAtIndex(list.0, i);
                if number(CFDictionaryGetValue(window, layer.0)) != Some(STATUS_ITEM_LEVEL) {
                    return None;
                }
                let area = CFDictionaryGetValue(window, bounds.0);
                if area.is_null() || value(area, &height)? > TALLEST {
                    return None;
                }
                Some((value(area, &x)?, value(area, &width)?))
            })
            .collect()
    }
}

#[derive(Default)]
pub struct Network {
    counters: HashMap<String, (u32, u32)>,
    pub address: Option<(String, String)>,
}
impl Network {
    /// Bytes received and sent since the last call, over hardware interfaces.
    /// VPN and bridge interfaces are skipped: their traffic is already counted.
    pub fn sample(&mut self) -> Option<(u64, u64)> {
        const AF_INET: u8 = 2;
        const AF_LINK: u8 = 18;
        let mut list = null_mut();
        if unsafe { getifaddrs(&mut list) } != 0 {
            return None;
        }
        let mut now = HashMap::new();
        self.address = None;
        let mut item = list;
        // SAFETY: the list and everything it points to live until freeifaddrs.
        unsafe {
            while let Some(entry) = item.as_ref() {
                item = entry.next;
                let name = CStr::from_ptr(entry.name).to_string_lossy();
                if entry.addr.is_null() || !name.starts_with("en") {
                    continue;
                }
                match *entry.addr.add(1) {
                    AF_LINK if !entry.data.is_null() => {
                        // struct if_data: ifi_ibytes and ifi_obytes at bytes 40 and 44.
                        let counters = (*entry.data.add(10), *entry.data.add(11));
                        now.insert(name.into_owned(), counters);
                    }
                    AF_INET if self.address.is_none() => {
                        let ip = std::array::from_fn::<u8, 4, _>(|i| *entry.addr.add(4 + i));
                        self.address =
                            Some((name.into_owned(), std::net::Ipv4Addr::from(ip).to_string()));
                    }
                    _ => {}
                }
            }
            freeifaddrs(list);
        }
        let first = self.counters.is_empty();
        let moved = now.iter().fold((0, 0), |(down, up), (name, new)| {
            self.counters.get(name).map_or((down, up), |old| {
                (
                    down + counter_delta(old.0, new.0),
                    up + counter_delta(old.1, new.1),
                )
            })
        });
        self.counters = now;
        (!first).then_some(moved)
    }
}

pub struct Process {
    pub name: String,
    /// Share of one core, as in Activity Monitor. Absent on the first sample.
    pub cpu: Option<f64>,
    pub memory: u64,
}
/// Reads this user's processes. macOS does not share other users' counters.
#[derive(Default)]
pub struct Processes {
    previous: HashMap<(i32, u64), u64>,
    taken: Option<Instant>,
}
impl Processes {
    pub fn sample(&mut self) -> Vec<Process> {
        let count = unsafe { proc_listallpids(null_mut(), 0) };
        let mut pids = vec![0_i32; usize::try_from(count).unwrap_or(0) + 64];
        let bytes = i32::try_from(size_of_val(&pids[..])).unwrap_or(0);
        let count = unsafe { proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
        pids.truncate(usize::try_from(count).unwrap_or(0));

        let mut timebase = [1_u32, 1];
        unsafe { mach_timebase_info(&mut timebase) };
        let to_ns = f64::from(timebase[0]) / f64::from(timebase[1].max(1));
        let now = Instant::now();
        let elapsed = self.taken.map(|t| now.duration_since(t).as_nanos() as f64);
        self.taken = Some(now);

        let mut seen = HashMap::new();
        let mut found = Vec::new();
        for pid in pids {
            // rusage_info_v0 is a 16-byte UUID and ten 64-bit counters.
            let mut usage = [0_u64; 12];
            if pid <= 0 || unsafe { proc_pid_rusage(pid, 0, usage.as_mut_ptr().cast()) } != 0 {
                continue;
            }
            let time = usage[2].saturating_add(usage[3]);
            let id = (pid, usage[10]); // Start time guards against a reused PID.
            let cpu = elapsed.filter(|&e| e > 0.0).and_then(|e| {
                let used = time.checked_sub(*self.previous.get(&id)?)?;
                Some(used as f64 * to_ns * 100.0 / e)
            });
            seen.insert(id, time);
            let mut name = [0_u8; 256];
            let length = unsafe { proc_name(pid, name.as_mut_ptr().cast(), 256) };
            let name = String::from_utf8_lossy(&name[..usize::try_from(length).unwrap_or(0)]);
            found.push(Process {
                name: if name.is_empty() {
                    format!("PID {pid}")
                } else {
                    name.into_owned()
                },
                cpu,
                memory: usage[9],
            });
        }
        self.previous = seen;
        found
    }
}

pub fn battery() -> Option<Battery> {
    let blob = OwnedCf::new(unsafe { IOPSCopyPowerSourcesInfo() })?;
    let list = OwnedCf::new(unsafe { IOPSCopyPowerSourcesList(blob.0) })?;
    let type_key = key(c"Type")?;
    let internal = key(c"InternalBattery")?;
    let now_key = key(c"Current Capacity")?;
    let max_key = key(c"Max Capacity")?;
    let power_key = key(c"Power Source State")?;
    let ac = key(c"AC Power")?;
    let battery = key(c"Battery Power")?;
    let charging_key = key(c"Is Charging")?;
    let empty_key = key(c"Time to Empty")?;
    let full_key = key(c"Time to Full Charge")?;
    // Borrowed source and description are used only while list and blob live.
    unsafe {
        for i in 0..CFArrayGetCount(list.0) {
            let src = CFArrayGetValueAtIndex(list.0, i);
            if src.is_null() {
                continue;
            }
            let dict = IOPSGetPowerSourceDescription(blob.0, src);
            if dict.is_null() {
                continue;
            }
            let kind = CFDictionaryGetValue(dict, type_key.0);
            if kind.is_null() || CFEqual(kind, internal.0) == 0 {
                continue;
            }
            let current = number(CFDictionaryGetValue(dict, now_key.0))?;
            let max = number(CFDictionaryGetValue(dict, max_key.0))?;
            let state = CFDictionaryGetValue(dict, power_key.0);
            let power = if state.is_null() {
                Power::Unknown
            } else if CFEqual(state, ac.0) != 0 {
                Power::Ac
            } else if CFEqual(state, battery.0) != 0 {
                Power::Battery
            } else {
                Power::Unknown
            };
            let charging = boolean(CFDictionaryGetValue(dict, charging_key.0));
            let estimate = match power {
                Power::Battery => Some(&empty_key),
                _ if charging => Some(&full_key),
                _ => None,
            };
            return Some(Battery {
                percent: percent(current, max)?,
                power,
                charging,
                // -1 means macOS is still estimating.
                minutes: estimate
                    .and_then(|k| number(CFDictionaryGetValue(dict, k.0)))
                    .filter(|&m| m > 0),
            });
        }
    }
    None
}

pub struct Host {
    port: u32,
    page_size: u64,
    cpu: Option<[u32; 4]>,
    cores: Vec<[u32; 4]>,
}
impl Host {
    pub fn new() -> Self {
        let port = unsafe { mach_host_self() };
        let mut page_size = 0;
        if port != 0 && unsafe { host_page_size(port, &mut page_size) } != 0 {
            page_size = 0;
        }
        Self {
            port,
            page_size: page_size as u64,
            cpu: None,
            cores: Vec::new(),
        }
    }
    pub fn cpu(&mut self) -> Option<CpuLoad> {
        if self.port == 0 {
            return None;
        }
        let mut ticks = [0_u32; 4];
        let mut words = 4;
        // HOST_CPU_LOAD_INFO takes four 32-bit natural_t counters.
        if unsafe { host_statistics(self.port, 3, ticks.as_mut_ptr().cast(), &mut words) } != 0
            || words != 4
        {
            self.cpu = None;
            return None;
        }
        self.cpu
            .replace(ticks)
            .and_then(|previous| cpu_load(previous, ticks))
    }
    /// Busy share of each core since the last call.
    pub fn cores(&mut self) -> Vec<f64> {
        let (mut cpus, mut info, mut words) = (0, null_mut(), 0);
        // PROCESSOR_CPU_LOAD_INFO (2) returns four counters for each core.
        if self.port == 0
            || unsafe { host_processor_info(self.port, 2, &mut cpus, &mut info, &mut words) } != 0
            || info.is_null()
        {
            return Vec::new();
        }
        // SAFETY: the kernel mapped `words` counters for us to read and free.
        let now: Vec<[u32; 4]> = unsafe {
            let ticks = std::slice::from_raw_parts(info, words as usize);
            let now = ticks
                .chunks_exact(4)
                .map(|c| [c[0], c[1], c[2], c[3]])
                .collect();
            vm_deallocate(mach_task_self_, info as usize, words as usize * 4);
            now
        };
        let previous = std::mem::replace(&mut self.cores, now);
        previous
            .iter()
            .zip(&self.cores)
            .map(|(a, b)| cpu_load(*a, *b).map_or(0.0, CpuLoad::busy))
            .collect()
    }
    pub fn ram(&self, physical: u64) -> Option<Ram> {
        if self.port == 0 {
            return None;
        }
        // HOST_VM_INFO64 revision 1 is 38 32-bit words, aligned to eight bytes.
        // It has compressor and anonymous counters and avoids requiring rev 2.
        #[repr(align(8))]
        struct Buffer([u32; 38]);
        let mut buf = Buffer([0; 38]);
        let mut words = 38;
        if unsafe { host_statistics64(self.port, 4, buf.0.as_mut_ptr().cast(), &mut words) } != 0
            || words < 36
        {
            return None;
        }
        // XNU vm_statistics64: wire=3, purgeable=22, compressor=32, internal=35.
        Ram::from_pages(
            buf.0[35],
            buf.0[3],
            buf.0[32],
            buf.0[22],
            self.page_size,
            physical,
        )
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        if self.port != 0 {
            unsafe {
                mach_port_deallocate(mach_task_self_, self.port);
            }
        }
    }
}

pub struct Awake {
    id: u32,
    pub mode: AwakeMode,
    pub ends: Option<(Instant, SystemTime)>,
}
impl Awake {
    pub fn create(mode: AwakeMode, duration: AwakeDuration) -> Result<Self, &'static str> {
        let kind = key(match mode {
            AwakeMode::Mac => c"PreventUserIdleSystemSleep",
            AwakeMode::Display => c"PreventUserIdleDisplaySleep",
        })
        .ok_or("macOS did not allow Keep Awake. Try again.")?;
        let name = key(c"Arkies Keep Awake").ok_or("macOS did not allow Keep Awake. Try again.")?;
        let release = key(c"TimeoutActionRelease").ok_or("macOS did not allow Keep Awake. Try again.")?;
        let seconds = match duration {
            AwakeDuration::Timed(s) => s,
            AwakeDuration::UntilOff => 0,
        };
        let mut id = 0_u32;
        let timeout_action = if seconds == 0 { null() } else { release.0 };
        let status = unsafe {
            IOPMAssertionCreateWithDescription(
                kind.0,
                name.0,
                null(),
                null(),
                null(),
                seconds as f64,
                timeout_action,
                &mut id,
            )
        };
        if status != 0 || id == 0 {
            return Err("macOS did not allow Keep Awake. Try again.");
        }
        let ends = if seconds == 0 {
            None
        } else {
            let d = Duration::from_secs(seconds);
            Some((Instant::now() + d, SystemTime::now() + d))
        };
        Ok(Self { id, mode, ends })
    }
    pub fn valid(&self) -> bool {
        OwnedCf::new(unsafe { IOPMAssertionCopyProperties(self.id) }).is_some()
    }
    pub fn remaining(&self) -> Option<Duration> {
        self.ends.map(|(i, w)| {
            i.saturating_duration_since(Instant::now())
                .min(w.duration_since(SystemTime::now()).unwrap_or_default())
        })
    }
    pub fn stop(&mut self) -> Result<(), &'static str> {
        if self.id == 0 {
            return Ok(());
        }
        if unsafe { IOPMAssertionRelease(self.id) } != 0 && self.valid() {
            return Err("Keep Awake did not stop. Quit Arkies to stop it.");
        }
        self.id = 0;
        Ok(())
    }
}
impl Drop for Awake {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
