//! The optional app list: which icons are outside Arkies, and switches to move
//! them. mover.rs does the work on another thread; this file runs on the main one.
#![deny(unsafe_op_in_unsafe_fn)]
use super::{
    add_item, arrange, change, class, flag, hide_icons, keep_shown, objc_msgSend, rect_of,
    save_our_place, selector, start_timer, text, ui, view, window, Id, ObjcBool, Sel, NIL,
};
use crate::mover::{self, App, Item};
use arkies::Layout;
use std::{
    cell::{Cell, RefCell},
    ffi::{CStr, CString},
    sync::Mutex,
};

pub const ITEM_TAG: isize = 900;
const ASKED_KEY: &CStr = c"ArkiesAskedAccess.v7";

#[derive(Clone)]
struct Move {
    item: Item,
    outside: bool,
    attempt: u32,
    /// Hide the icons again when done.
    hide: bool,
}

#[derive(Clone)]
pub struct Entry {
    pub item: Item,
    pub outside: bool,
}

thread_local! {
    static ENTRIES: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
    static MOVE: RefCell<Option<Move>> = const { RefCell::new(None) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
    static FAILED: RefCell<Option<String>> = const { RefCell::new(None) };
    static MENU: Cell<(Id, Id)> = const { Cell::new((NIL, NIL)) };
}
static RESULT: Mutex<Option<Vec<Item>>> = Mutex::new(None);

pub fn is_allowed() -> bool {
    mover::is_allowed()
}
pub fn entries() -> Vec<Entry> {
    ENTRIES.with_borrow(Clone::clone)
}
pub fn is_moving() -> bool {
    MOVE.with_borrow(Option::is_some)
}

/// What to say above the list.
pub fn status() -> String {
    if let Some(m) = MOVE.with_borrow(Clone::clone) {
        return format!("Moving {}\u{2026}", m.item.name);
    }
    if let Some(name) = FAILED.with_borrow(Clone::clone) {
        return format!("macOS did not move {name}. Try to move it by hand below.");
    }
    if !ENTRIES.with_borrow(Vec::is_empty) {
        "Checked icons always stay in the menu bar. The others are inside Arkies.".into()
    } else if BUSY.get() {
        "Looking for icons\u{2026}".into()
    } else {
        "No app icons found in the menu bar.".into()
    }
}

/// Has the user asked for access before? Then macOS does not ask again.
pub fn was_asked() -> bool {
    unsafe { super::preference(ASKED_KEY, 0) != 0 }
}

unsafe fn rust_string(value: Id) -> String {
    unsafe {
        let bytes = if value.is_null() {
            std::ptr::null()
        } else {
            send!(value, c"UTF8String" => *const std::ffi::c_char)
        };
        if bytes.is_null() {
            String::new()
        } else {
            CStr::from_ptr(bytes).to_string_lossy().into_owned()
        }
    }
}

unsafe fn running_apps() -> Vec<App> {
    unsafe {
        let workspace = send!(class(c"NSWorkspace"), c"sharedWorkspace" => Id);
        let list = send!(workspace, c"runningApplications" => Id);
        let own = i32::try_from(std::process::id()).unwrap_or(0);
        (0..send!(list, c"count" => usize))
            .map(|i| {
                let app = send!(list, c"objectAtIndex:" => Id, i => usize);
                App {
                    name: rust_string(send!(app, c"localizedName" => Id)),
                    bundle: rust_string(send!(app, c"bundleIdentifier" => Id)),
                    pid: send!(app, c"processIdentifier" => i32),
                }
            })
            .filter(|app| app.pid > 0 && app.pid != own)
            .collect()
    }
}

/// The left edge and width of our icon.
unsafe fn our_frame() -> Option<(f64, f64)> {
    let ui = ui()?;
    unsafe {
        let window = send!(ui.toggle_button, c"window" => Id);
        (!window.is_null()).then(|| {
            let frame = rect_of(window, c"frame");
            (frame.origin.x, frame.size.width)
        })
    }
}

/// Runs the pending move, if any, and then a scan, away from the main thread.
fn start_work(job: Option<(Move, (f64, f64))>) {
    let Some(ui) = ui() else { return };
    BUSY.set(true);
    let apps = unsafe { running_apps() };
    let target = ui.target as usize;
    std::thread::spawn(move || {
        if let Some((m, ours)) = job {
            if let Some(app) = apps.iter().find(|a| a.pid == m.item.pid) {
                mover::drag(app, &m.item, ours, m.outside, m.attempt);
            }
        }
        let found = mover::scan(&apps);
        if let Ok(mut slot) = RESULT.lock() {
            *slot = Some(found);
        }
        // SAFETY: the action target lives as long as the app.
        unsafe {
            send!(target as Id, c"performSelectorOnMainThread:withObject:waitUntilDone:" => (),
                selector(c"itemsReady:") => Sel, NIL => Id, flag(false) => ObjcBool);
        }
    });
}

/// Looks at the menu bar again. Does nothing without permission.
pub fn scan() {
    if is_allowed() && !BUSY.get() && !is_moving() {
        start_work(None);
    }
    show();
}
pub extern "C" fn scan_action(_: Id, _: Sel, _: Id) {
    scan();
}

pub extern "C" fn ready(_: Id, _: Sel, _: Id) {
    BUSY.set(false);
    let found = RESULT.lock().ok().and_then(|mut slot| slot.take());
    let (Some(found), Some((left, width))) = (found, unsafe { our_frame() }) else {
        MOVE.take();
        show();
        return;
    };
    let middle = left + width / 2.0;
    let entries: Vec<Entry> = found
        .into_iter()
        .map(|item| Entry {
            outside: item.middle() > middle,
            item,
        })
        .collect();
    let moved = MOVE.with_borrow(Clone::clone);
    let landed = moved.as_ref().is_some_and(|m| {
        entries
            .iter()
            .any(|e| e.item.is_same(&m.item) && e.outside == m.outside)
    });
    ENTRIES.replace(entries);
    if let Some(mut m) = moved {
        eprintln!("Arkies: move attempt {} landed: {landed}", m.attempt + 1);
        if !landed && m.attempt == 0 {
            m.attempt = 1;
            MOVE.replace(Some(m.clone()));
            start_work(Some((m, (left, width))));
            return;
        }
        MOVE.take();
        FAILED.replace((!landed).then(|| m.item.name.clone()));
        if landed {
            change(|r| r.moved = true);
            if let Some(ui) = ui() {
                unsafe { save_our_place(ui) };
            }
        }
        if m.hide {
            hide_icons();
        }
    }
    show();
}

/// A switch in the window or the menu: moves that icon to the other side.
pub extern "C" fn flip(_: Id, _: Sel, sender: Id) {
    let index = unsafe { send!(sender, c"tag" => isize) } - ITEM_TAG;
    let entry = usize::try_from(index)
        .ok()
        .and_then(|i| ENTRIES.with_borrow(|all| all.get(i).cloned()));
    let (Some(entry), Some(v)) = (entry, view()) else {
        return;
    };
    if is_allowed() && !is_moving() && !BUSY.get() && !v.ui.divider.is_null() {
        FAILED.take();
        let hide = v.layout != Layout::Visible;
        arrange::close();
        keep_shown(NIL, NIL, NIL);
        MOVE.replace(Some(Move {
            item: entry.item,
            outside: !entry.outside,
            attempt: 0,
            hide,
        }));
        // Wait until the icons are in place, and a menu has closed.
        unsafe {
            let timer = start_timer(0.6, v.ui.target, c"startMove:", false);
            send!(timer, c"release" => ()); // The run loop keeps it.
        }
    }
    show();
}

pub extern "C" fn start_move(_: Id, _: Sel, _: Id) {
    let job = MOVE.with_borrow(Clone::clone);
    match (job, unsafe { our_frame() }) {
        (Some(m), Some(ours)) => start_work(Some((m, ours))),
        _ => {
            MOVE.take();
            show();
        }
    }
}

/// Asks for Accessibility, or opens its settings if macOS has asked before.
pub extern "C" fn allow(_: Id, _: Sel, _: Id) {
    unsafe {
        let asked = was_asked();
        let yes = send!(class(c"NSNumber"), c"numberWithBool:" => Id, flag(true) => ObjcBool);
        let options = send!(class(c"NSDictionary"), c"dictionaryWithObject:forKey:" => Id,
            yes => Id, text(c"AXTrustedCheckOptionPrompt") => Id);
        mover::request(options);
        if asked {
            let address = c"x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
            let url = send!(class(c"NSURL"), c"URLWithString:" => Id, text(address) => Id);
            let workspace = send!(class(c"NSWorkspace"), c"sharedWorkspace" => Id);
            let _ = send!(workspace, c"openURL:" => ObjcBool, url => Id);
        }
        super::save_preference(ASKED_KEY, 1);
        wait_for_access();
    }
    show();
}

/// Checks each second while the window waits for the user to allow access.
unsafe fn wait_for_access() {
    if let Some(ui) = ui() {
        unsafe {
            let timer = start_timer(1.0, ui.target, c"checkAccess:", false);
            send!(timer, c"release" => ());
        }
    }
}
pub extern "C" fn check_access(_: Id, _: Sel, _: Id) {
    if is_allowed() {
        scan();
    } else if window::is_visible() {
        unsafe { wait_for_access() };
    }
}

/// Adds the submenu. It stays hidden until the list can be used.
pub unsafe fn install(menu: Id, target: Id) {
    unsafe {
        let item = add_item(menu, c"Keep outside Arkies", c"scanItems:", c"", target);
        let sub = send!(class(c"NSMenu"), c"new" => Id);
        send!(sub, c"setAutoenablesItems:" => (), flag(false) => ObjcBool);
        send!(item, c"setSubmenu:" => (), sub => Id);
        send!(item, c"setHidden:" => (), flag(true) => ObjcBool);
        send!(sub, c"release" => ());
        MENU.set((item, sub));
    }
}

/// Updates the window page and the menu.
pub fn show() {
    let Some(v) = view() else { return };
    let usable = is_allowed() && !v.ui.divider.is_null();
    let entries = entries();
    window::show_items(&entries, usable);
    let (item, sub) = MENU.get();
    if item.is_null() {
        return;
    }
    unsafe {
        let hidden = !usable || entries.is_empty();
        send!(item, c"setHidden:" => (), flag(hidden) => ObjcBool);
        let count = usize::try_from(send!(sub, c"numberOfItems" => isize)).unwrap_or(0);
        for i in (entries.len()..count).rev() {
            send!(sub, c"removeItemAtIndex:" => (), i as isize => isize);
        }
        for (i, entry) in entries.iter().enumerate() {
            let title = CString::new(entry.item.name.as_str()).unwrap_or_default();
            let row = if i < count {
                send!(sub, c"itemAtIndex:" => Id, i as isize => isize)
            } else {
                add_item(sub, &title, c"flipItem:", c"", v.ui.target)
            };
            send!(row, c"setTitle:" => (), text(&title) => Id);
            send!(row, c"setTag:" => (), ITEM_TAG + i as isize => isize);
            send!(row, c"setState:" => (), isize::from(entry.outside) => isize);
            send!(row, c"setEnabled:" => (), flag(!is_moving()) => ObjcBool);
        }
    }
}

/// The app's own icon, for the list. Borrowed.
pub unsafe fn app_icon(tag: isize) -> Id {
    let pid = usize::try_from(tag - ITEM_TAG)
        .ok()
        .and_then(|i| ENTRIES.with_borrow(|all| all.get(i).map(|e| e.item.pid)));
    let Some(pid) = pid else { return NIL };
    unsafe {
        let app = send!(class(c"NSRunningApplication"),
            c"runningApplicationWithProcessIdentifier:" => Id, pid => i32);
        if app.is_null() {
            NIL
        } else {
            send!(app, c"icon" => Id)
        }
    }
}
