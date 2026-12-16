//! Lists and moves other apps' menu bar icons. This is the only file that uses
//! the Accessibility permission, and only after the user has allowed it.
//! Everything here may run on a worker thread; it does not touch AppKit.
#![deny(unsafe_op_in_unsafe_fn)]
use std::{
    ffi::{c_char, c_void, CStr},
    ptr::{null, null_mut},
    thread::sleep,
    time::Duration,
};

type Cf = *const c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Pair {
    a: f64,
    b: f64,
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(object: Cf);
    fn CFStringCreateWithCString(alloc: Cf, value: *const c_char, encoding: u32) -> Cf;
    fn CFStringGetCString(text: Cf, out: *mut c_char, size: isize, encoding: u32) -> u8;
    fn CFStringGetTypeID() -> usize;
    fn CFArrayGetTypeID() -> usize;
    fn CFArrayGetCount(list: Cf) -> isize;
    fn CFArrayGetValueAtIndex(list: Cf, index: isize) -> Cf;
    fn CFGetTypeID(value: Cf) -> usize;
}
#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXUIElementCreateApplication(pid: i32) -> Cf;
    fn AXUIElementSetMessagingTimeout(element: Cf, seconds: f32) -> i32;
    fn AXUIElementCopyAttributeValue(element: Cf, name: Cf, out: *mut Cf) -> i32;
    fn AXUIElementGetTypeID() -> usize;
    fn AXValueGetTypeID() -> usize;
    fn AXValueGetValue(value: Cf, kind: u32, out: *mut c_void) -> u8;
    fn CGEventCreate(source: Cf) -> Cf;
    fn CGEventGetLocation(event: Cf) -> Pair;
    fn CGEventCreateMouseEvent(source: Cf, kind: u32, at: Pair, button: u32) -> Cf;
    fn CGEventSetFlags(event: Cf, flags: u64);
    fn CGEventPost(tap: u32, event: Cf);
    fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
    fn CGWarpMouseCursorPosition(at: Pair) -> i32;
    fn CGAssociateMouseAndMouseCursorPosition(connected: u32) -> i32;
}

const UTF8: u32 = 0x0800_0100;

struct Owned(Cf);
impl Owned {
    fn new(value: Cf) -> Option<Self> {
        // Lazy on purpose: even an unused Self(null) would be released.
        (!value.is_null()).then(|| Self(value))
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: created by a Create or Copy call and released once.
        unsafe { CFRelease(self.0) };
    }
}

pub fn is_allowed() -> bool {
    unsafe { AXIsProcessTrusted() != 0 }
}

/// A running app to look at.
#[derive(Debug, Clone)]
pub struct App {
    pub name: String,
    pub bundle: String,
    pub pid: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub name: String,
    pub pid: i32,
    /// Which of the app's own items this is.
    key: String,
    x: f64,
    y: f64,
    width: f64,
}
impl Item {
    pub fn middle(&self) -> f64 {
        self.x + self.width / 2.0
    }
    pub fn is_same(&self, other: &Self) -> bool {
        self.pid == other.pid && self.key == other.key
    }
}

fn attribute(element: Cf, name: &CStr) -> Option<Owned> {
    unsafe {
        let name = Owned::new(CFStringCreateWithCString(null(), name.as_ptr(), UTF8))?;
        let mut out = null();
        let status = AXUIElementCopyAttributeValue(element, name.0, &mut out);
        let out = Owned::new(out)?;
        (status == 0).then_some(out)
    }
}
fn string(element: Cf, name: &CStr) -> Option<String> {
    let value = attribute(element, name)?;
    let mut buffer = [0 as c_char; 512];
    unsafe {
        let ok = CFGetTypeID(value.0) == CFStringGetTypeID()
            && CFStringGetCString(value.0, buffer.as_mut_ptr(), 512, UTF8) != 0;
        let text = ok.then(|| CStr::from_ptr(buffer.as_ptr()).to_string_lossy().into_owned())?;
        (!text.trim().is_empty()).then_some(text)
    }
}
fn pair(element: Cf, name: &CStr, kind: u32) -> Option<Pair> {
    let value = attribute(element, name)?;
    let mut out = Pair::default();
    unsafe {
        (CFGetTypeID(value.0) == AXValueGetTypeID()
            && AXValueGetValue(value.0, kind, (&raw mut out).cast()) != 0)
            .then_some(out)
    }
}

/// System items that macOS keeps in place.
fn is_fixed(id: &str) -> bool {
    ["clock", "controlcenter"]
        .iter()
        .any(|end| id.to_lowercase().ends_with(&format!("menuextra.{end}")))
}

/// System items say things like "Wi-Fi, connected, 3 bars"; keep the name.
fn system_name(description: Option<String>, id: &str) -> String {
    description
        .and_then(|d| d.split(',').next().map(|n| n.trim().to_owned()))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| id.rsplit('.').next().unwrap_or("System").to_owned())
}

fn items_of(app: &App) -> Vec<Item> {
    const POINT: u32 = 1;
    const SIZE: u32 = 2;
    let mut found = Vec::new();
    let read = || -> Option<(Owned, Owned, Owned)> {
        unsafe {
            let root = Owned::new(AXUIElementCreateApplication(app.pid))?;
            // Do not wait long for an app that is busy.
            AXUIElementSetMessagingTimeout(root.0, 0.25);
            let bar = attribute(root.0, c"AXExtrasMenuBar")?;
            if CFGetTypeID(bar.0) != AXUIElementGetTypeID() {
                return None;
            }
            let children = attribute(bar.0, c"AXChildren")?;
            (CFGetTypeID(children.0) == CFArrayGetTypeID()).then_some((root, bar, children))
        }
    };
    let Some((_root, _bar, children)) = read() else {
        return found;
    };
    let system = app.bundle == "com.apple.controlcenter" || app.bundle == "com.apple.systemuiserver";
    for i in 0..unsafe { CFArrayGetCount(children.0) } {
        let child = unsafe { CFArrayGetValueAtIndex(children.0, i) };
        if child.is_null() || unsafe { CFGetTypeID(child) != AXUIElementGetTypeID() } {
            continue;
        }
        let (Some(at), Some(size)) = (
            pair(child, c"AXPosition", POINT),
            pair(child, c"AXSize", SIZE),
        ) else {
            continue;
        };
        let id = string(child, c"AXIdentifier").unwrap_or_default();
        if size.a < 1.0 || size.b < 1.0 || is_fixed(&id) {
            continue;
        }
        let name = if system {
            system_name(string(child, c"AXDescription"), &id)
        } else {
            app.name.clone()
        };
        let key = if id.is_empty() { format!("#{i}") } else { id };
        found.push(Item {
            name,
            pid: app.pid,
            key,
            x: at.a,
            y: at.b + size.b / 2.0,
            width: size.a,
        });
    }
    if !system && found.len() > 1 {
        for (i, item) in found.iter_mut().enumerate().skip(1) {
            item.name = format!("{} {}", item.name, i + 1);
        }
    }
    found
}

/// Every menu bar icon that can move, sorted by name.
pub fn scan(apps: &[App]) -> Vec<Item> {
    if !is_allowed() {
        return Vec::new();
    }
    let mut all: Vec<Item> = apps.iter().flat_map(items_of).collect();
    all.sort_by_key(|item| item.name.to_lowercase());
    all
}

/// Where to drop an icon so that it lands on the wanted side of ours.
fn drop_place((left, width): (f64, f64), outside: bool, attempt: u32) -> f64 {
    let past = f64::from(attempt) * 18.0;
    if outside {
        left + width + 4.0 + past
    } else {
        left - 12.0 - past
    }
}

/// Command-drags one icon past ours, as the user would, then puts the pointer
/// back. The icons must be showing.
pub fn drag(app: &App, item: &Item, ours: (f64, f64), outside: bool, attempt: u32) {
    const MOVED: u32 = 5;
    const DOWN: u32 = 1;
    const UP: u32 = 2;
    const DRAGGED: u32 = 6;
    const COMMAND: u64 = 0x10_0000;
    const STEPS: u32 = 14;
    if !is_allowed() {
        return;
    }
    let Some(now) = items_of(app).into_iter().find(|i| i.is_same(item)) else {
        return;
    };
    let pause = |ms| sleep(Duration::from_millis(ms));
    unsafe {
        // Never mix with a click that the user is making.
        for _ in 0..40 {
            if !CGEventSourceButtonState(0, 0) {
                break;
            }
            pause(50);
        }
        if CGEventSourceButtonState(0, 0) || now.middle() < 0.0 {
            return;
        }
        let Some(event) = Owned::new(CGEventCreate(null())) else {
            return;
        };
        let pointer = CGEventGetLocation(event.0);
        let post = |kind, x: f64| {
            let at = Pair { a: x, b: now.y };
            if let Some(event) = Owned::new(CGEventCreateMouseEvent(null(), kind, at, 0)) {
                CGEventSetFlags(event.0, if kind == MOVED { 0 } else { COMMAND });
                CGEventPost(0, event.0);
            }
        };
        let (from, to) = (now.middle(), drop_place(ours, outside, attempt));
        CGAssociateMouseAndMouseCursorPosition(0);
        post(MOVED, from);
        pause(30);
        post(DOWN, from);
        pause(60);
        for step in 1..=STEPS {
            post(DRAGGED, from + (to - from) * f64::from(step) / f64::from(STEPS));
            pause(12);
        }
        pause(80);
        post(UP, to);
        pause(30);
        CGWarpMouseCursorPosition(pointer);
        CGAssociateMouseAndMouseCursorPosition(1);
    }
    pause(450); // Let macOS finish moving the icons.
}

/// Asks macOS to show its own permission request. Main thread.
pub fn request(options: *mut c_void) {
    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXIsProcessTrustedWithOptions(options: Cf) -> u8;
    }
    if options != null_mut() {
        unsafe { AXIsProcessTrustedWithOptions(options) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_result_is_not_released() {
        assert!(Owned::new(null()).is_none());
    }

    #[test]
    fn system_items_use_only_their_name() {
        let wifi = Some("Wi\u{2011}Fi, connected, 3 bars".to_owned());
        assert_eq!(system_name(wifi, "com.apple.menuextra.wifi"), "Wi\u{2011}Fi");
        assert_eq!(system_name(None, "com.apple.menuextra.sound"), "sound");
        assert_eq!(system_name(Some(" ,".into()), ""), "");
    }

    #[test]
    fn the_clock_and_control_center_are_not_offered() {
        assert!(is_fixed("com.apple.menuextra.clock"));
        assert!(is_fixed("com.apple.menuextra.controlcenter"));
        assert!(!is_fixed("com.apple.menuextra.wifi"));
        assert!(!is_fixed(""));
    }

    #[test]
    fn icons_are_dropped_on_the_wanted_side() {
        for attempt in 0..2 {
            assert!(drop_place((1400., 49.), true, attempt) > 1449.0);
            assert!(drop_place((1400., 49.), false, attempt) < 1399.0);
        }
    }
}
