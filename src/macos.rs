//! AppKit bridge. All Cocoa objects and callbacks stay on AppKit's main thread.
//! Only the documented Apple APIs for our own status items are called here.
#![deny(unsafe_op_in_unsafe_fn)]

use std::{
    cell::RefCell,
    ffi::{c_char, c_void, CStr, CString},
    mem::size_of,
    ptr::null_mut,
};

use arkies::{
    appearance::{Appearance, Icon, Profile, Tint},
    rehide_seconds, Controller, Event, Layout, DEFAULT_REHIDE_SECONDS, DIVIDER_WIDTH,
    REHIDE_CHOICES,
};

type Id = *mut c_void;
type Sel = *mut c_void;
type Implementation = extern "C" fn(Id, Sel, Id);
const NIL: Id = null_mut();

#[repr(C)]
struct OsVersion {
    major: isize,
    minor: isize,
    patch: isize,
}

#[repr(C)]
struct Point {
    x: f64,
    y: f64,
}

#[repr(C)]
struct Size {
    width: f64,
    height: f64,
}

#[repr(C)]
struct Rect {
    origin: Point,
    size: Size,
}

#[cfg(target_arch = "aarch64")]
type ObjcBool = bool;
#[cfg(target_arch = "x86_64")]
type ObjcBool = i8;

fn flag(value: bool) -> ObjcBool {
    #[cfg(target_arch = "aarch64")]
    return value;
    #[cfg(target_arch = "x86_64")]
    return i8::from(value);
}

#[link(name = "AppKit", kind = "framework")]
extern "C" {
    static NSApplicationWillTerminateNotification: Id;
}

#[link(name = "Foundation", kind = "framework")]
extern "C" {
    static NSRunLoopCommonModes: Id;
}

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_allocateClassPair(parent: Id, name: *const c_char, extra: usize) -> Id;
    fn class_addMethod(
        class: Id,
        selector: Sel,
        imp: *const c_void,
        types: *const c_char,
    ) -> ObjcBool;
    fn objc_registerClassPair(class: Id);
    fn objc_disposeClassPair(class: Id);
    fn objc_msgSend();
    #[cfg(target_arch = "x86_64")]
    fn objc_msgSend_stret();
}

// SAFETY: Every call site specifies the SDK signature for its selector. These
// use scalar/object arguments and a repr(C) version argument by value.
// Returns are scalars or two doubles; see rect_of for larger results (stret).
// All receivers are returned by AppKit/Foundation or are our own action target.
macro_rules! send {
    ($receiver:expr, $selector:expr => $ret:ty $(, $arg:expr => $typ:ty)* $(,)?) => {{
        let call: unsafe extern "C" fn(Id, Sel $(, $typ)*) -> $ret =
            std::mem::transmute(objc_msgSend as *const ());
        call($receiver, selector($selector) $(, $arg)*)
    }};
}

/// Sends a selector without arguments that returns an NSRect.
unsafe fn rect_of(receiver: Id, name: &CStr) -> Rect {
    unsafe {
        #[cfg(target_arch = "aarch64")]
        return send!(receiver, name => Rect);
        #[cfg(target_arch = "x86_64")]
        {
            // The Intel ABI returns a structure this large through a pointer.
            let call: unsafe extern "C" fn(*mut Rect, Id, Sel) =
                std::mem::transmute(objc_msgSend_stret as *const ());
            let mut out = std::mem::zeroed::<Rect>();
            call(&mut out, receiver, selector(name));
            out
        }
    }
}

#[path = "apps.rs"]
mod apps;

#[path = "arrange.rs"]
mod arrange;

#[path = "draw.rs"]
mod draw;

#[path = "stats_items.rs"]
mod stats_items;

#[path = "system_panel.rs"]
mod system_panel;

#[path = "theme.rs"]
mod theme;

#[path = "work_panel.rs"]
mod work_panel;

#[path = "window.rs"]
mod window;

unsafe fn selector(name: &CStr) -> Sel {
    unsafe { sel_registerName(name.as_ptr()) }
}

unsafe fn class(name: &CStr) -> Id {
    unsafe { objc_getClass(name.as_ptr()) }
}

unsafe fn text(value: &CStr) -> Id {
    unsafe {
        send!(class(c"NSString"), c"stringWithUTF8String:" => Id, value.as_ptr() => *const c_char)
    }
}

#[derive(Clone, Copy)]
struct Ui {
    app: Id,
    bar: Id,
    menu: Id,
    toggle: Id,
    toggle_button: Id,
    divider: Id,
    divider_button: Id,
    target: Id,
    flip: Id,
    keep_shown: Id,
    arrange: Id,
    style_items: [Id; 17],
}

struct Runtime {
    ui: Ui,
    organizer_available: bool,
    state: Controller,
    appearance: Appearance,
    rehide: isize,
    hover: bool,
    /// The divider is on the wrong side of the Arkies icon.
    misplaced: bool,
    /// The user may have moved an icon since the last hide.
    moved: bool,
    /// Items right of our icon when the guide opened.
    outside: usize,
    timer: Id,   // Owned (+1) until cancellation or expiry.
    monitor: Id, // Owned (+1) global mouse monitor.
}

/// A copy of everything the controls show, so no borrow crosses UI calls.
#[derive(Clone, Copy)]
struct View {
    ui: Ui,
    layout: Layout,
    width: f64,
    appearance: Appearance,
    rehide: isize,
    hover: bool,
    misplaced: bool,
}

thread_local! {
    static RUNTIME: RefCell<Option<Runtime>> = const { RefCell::new(None) };
}

fn view() -> Option<View> {
    RUNTIME.with(|slot| {
        slot.try_borrow().ok()?.as_ref().map(|r| View {
            ui: r.ui,
            layout: r.state.layout(),
            width: r.state.divider_width(),
            appearance: r.appearance,
            rehide: r.rehide,
            hover: r.hover,
            misplaced: r.misplaced,
        })
    })
}
fn ui() -> Option<Ui> {
    view().map(|v| v.ui)
}
fn change<T>(edit: impl FnOnce(&mut Runtime) -> T) -> Option<T> {
    RUNTIME.with(|slot| slot.try_borrow_mut().ok()?.as_mut().map(edit))
}

unsafe fn preference(key: &CStr, default: isize) -> isize {
    unsafe {
        let defaults = send!(class(c"NSUserDefaults"), c"standardUserDefaults" => Id);
        if send!(defaults, c"objectForKey:" => Id, text(key) => Id).is_null() {
            default
        } else {
            send!(defaults, c"integerForKey:" => isize, text(key) => Id)
        }
    }
}
unsafe fn save_preference(key: &CStr, value: isize) {
    unsafe {
        let defaults = send!(class(c"NSUserDefaults"), c"standardUserDefaults" => Id);
        send!(defaults, c"setInteger:forKey:" => (), value => isize, text(key) => Id);
    }
}

/// Returns an owned timer that also runs while menus are open.
unsafe fn start_timer(seconds: f64, target: Id, action: &CStr, repeats: bool) -> Id {
    unsafe {
        let timer = send!(class(c"NSTimer"),
            c"timerWithTimeInterval:target:selector:userInfo:repeats:" => Id,
            seconds => f64, target => Id, selector(action) => Sel,
            NIL => Id, flag(repeats) => ObjcBool);
        if !timer.is_null() {
            send!(timer, c"retain" => Id);
            let run_loop = send!(class(c"NSRunLoop"), c"mainRunLoop" => Id);
            send!(run_loop, c"addTimer:forMode:" => (), timer => Id, NSRunLoopCommonModes => Id);
        }
        timer
    }
}

// AppKit stores each item's place, measured from the right, under this key.
fn place_key(name: &CStr) -> CString {
    CString::new([b"NSStatusItem Preferred Position ", name.to_bytes()].concat())
        .expect("status item names have no NUL bytes")
}

/// Creates an owned item. `place` is used only when macOS has no saved place.
unsafe fn new_status_item(bar: Id, name: &CStr, place: f64) -> Option<(Id, Id)> {
    unsafe {
        let defaults = send!(class(c"NSUserDefaults"), c"standardUserDefaults" => Id);
        let key = place_key(name);
        if send!(defaults, c"objectForKey:" => Id, text(&key) => Id).is_null() {
            send!(defaults, c"setDouble:forKey:" => (), place => f64, text(&key) => Id);
        }
        let item = send!(bar, c"statusItemWithLength:" => Id, DIVIDER_WIDTH => f64);
        if item.is_null() {
            return None;
        }
        send!(item, c"retain" => Id);
        send!(item, c"setAutosaveName:" => (), text(name) => Id);
        let button = send!(item, c"button" => Id);
        if button.is_null() {
            remove_status_item(bar, item);
            return None;
        }
        Some((item, button))
    }
}
/// This also makes macOS forget the item's saved place.
unsafe fn remove_status_item(bar: Id, item: Id) {
    unsafe {
        send!(bar, c"removeStatusItem:" => (), item => Id);
        send!(item, c"release" => ());
    }
}

unsafe fn send_on_both_clicks(button: Id) {
    const LEFT_UP: u64 = 1 << 2;
    const RIGHT_UP: u64 = 1 << 4;
    unsafe {
        let _ = send!(button, c"sendActionOn:" => isize, LEFT_UP | RIGHT_UP => u64);
    }
}
/// Is the current event a right-click or Control-click?
unsafe fn wants_menu() -> bool {
    unsafe {
        let app = send!(class(c"NSApplication"), c"sharedApplication" => Id);
        let event = send!(app, c"currentEvent" => Id);
        if event.is_null() {
            return false;
        }
        let kind = send!(event, c"type" => usize);
        let control = send!(event, c"modifierFlags" => usize) & (1 << 18) != 0;
        matches!(kind, 3 | 4) || (matches!(kind, 1 | 2) && control)
    }
}
unsafe fn command_is_down() -> bool {
    unsafe { send!(class(c"NSEvent"), c"modifierFlags" => usize) & (1 << 20) != 0 }
}
/// Opens the Arkies menu under one of our items. Returns after it closes.
unsafe fn pop_menu(item: Id, button: Id) {
    apps::scan(); // The list may be old; it updates while the menu is open.
    if let Some(ui) = ui() {
        unsafe {
            send!(item, c"setMenu:" => (), ui.menu => Id);
            send!(button, c"performClick:" => (), NIL => Id);
            send!(item, c"setMenu:" => (), NIL => Id);
        }
    }
}

unsafe fn add_item(menu: Id, title: &CStr, action: &CStr, key: &CStr, target: Id) -> Id {
    unsafe {
        let item = send!(class(c"NSMenuItem"), c"alloc" => Id);
        let item = send!(item, c"initWithTitle:action:keyEquivalent:" => Id,
            text(title) => Id, selector(action) => Sel, text(key) => Id);
        send!(item, c"setTarget:" => (), target => Id);
        send!(menu, c"addItem:" => (), item => Id);
        send!(item, c"release" => ());
        item
    }
}

/// Returns an owned image, or null for the text style.
// Resource identifiers come only from closed enums, never from external paths.
unsafe fn load_icon(icon: Icon, tint: Tint, tucked: bool) -> Id {
    unsafe {
        let Some(stem) = icon.resource_stem() else {
            return NIL;
        };
        let state = if tucked { "tucked" } else { "open" };
        let Ok(name) = CString::new(format!("{stem}-{}-{state}", tint.resource_stem())) else {
            return NIL;
        };
        let bundle = send!(class(c"NSBundle"), c"mainBundle" => Id);
        let path = send!(bundle, c"pathForResource:ofType:" => Id, text(&name) => Id, text(c"png") => Id);
        if path.is_null() {
            return NIL;
        }
        let image = send!(class(c"NSImage"), c"alloc" => Id);
        send!(image, c"initWithContentsOfFile:" => Id, path => Id)
    }
}

unsafe fn update_icon(ui: Ui, tucked: bool, appearance: Appearance) {
    unsafe {
        let image = load_icon(appearance.icon, appearance.tint, tucked);
        if !image.is_null() {
            let (width, height) = appearance.icon.image_size(appearance.profile);
            send!(image, c"setSize:" => (), Size { width, height } => Size);
            send!(image, c"setTemplate:" => (), flag(appearance.tint == Tint::Adaptive) => ObjcBool);
        }
        send!(ui.toggle_button, c"setImage:" => (), image => Id);
        update_caption(ui, tucked, appearance);
        if !image.is_null() {
            send!(image, c"release" => ());
        }
        let desc = match (ui.divider.is_null(), tucked) {
            (true, _) => c"Arkies",
            (false, true) => c"Arkies: show hidden icons",
            (false, false) => c"Arkies: hide icons",
        };
        send!(ui.toggle_button, c"setToolTip:" => (), text(desc) => Id);
        if send!(ui.toggle_button, c"respondsToSelector:" => ObjcBool, selector(c"setAccessibilityLabel:") => Sel)
            == flag(true)
        {
            send!(ui.toggle_button, c"setAccessibilityLabel:" => (), text(desc) => Id);
        }
    }
}

unsafe fn update_caption(ui: Ui, tucked: bool, appearance: Appearance) {
    unsafe {
        let image = send!(ui.toggle_button, c"image" => Id);
        let has_graphic = !image.is_null();
        let awake = system_panel::is_awake();
        let label = match (has_graphic, awake, tucked) {
            (true, true, _) => c"Awake",
            (true, false, _) => c"",
            (false, true, _) => c"Arkies  Awake",
            (false, false, true) => c"Arkies −",
            (false, false, false) => c"Arkies",
        };
        let width = appearance
            .icon
            .status_width(appearance.profile, has_graphic)
            + if awake { 46.0 } else { 0.0 };
        send!(ui.toggle, c"setLength:" => (), width => f64);
        send!(ui.toggle_button, c"setTitle:" => (), text(label) => Id);
        let position = match (has_graphic, awake) {
            (false, _) => 0_isize,
            (true, true) => 2,
            (true, false) => 1,
        };
        send!(ui.toggle_button, c"setImagePosition:" => (), position => isize);
    }
}

fn refresh_caption() {
    if let Some(v) = view() {
        unsafe { update_caption(v.ui, v.layout == Layout::Hidden, v.appearance) };
    }
}

fn render() {
    let Some(v) = view() else { return };
    let (ui, prefs) = (v.ui, v.appearance);
    let tucked = v.layout == Layout::Hidden;
    let enabled = !ui.divider.is_null();
    unsafe {
        update_icon(ui, tucked, prefs);
        for item in ui.style_items {
            let tag = send!(item, c"tag" => isize);
            let checked = tag == 100 + prefs.icon as isize
                || tag == 200 + prefs.tint as isize
                || tag == 300 + prefs.profile as isize;
            send!(item, c"setState:" => (), isize::from(checked) => isize);
        }
        window::render(v);
        if enabled {
            if send!(ui.divider, c"length" => f64) != v.width {
                send!(ui.divider, c"setLength:" => (), v.width => f64);
            }
            if !tucked {
                remove_padding(ui.divider_button);
            }
        }
        let title = if tucked { c"Show icons" } else { c"Hide icons" };
        send!(ui.flip, c"setTitle:" => (), text(title) => Id);
        send!(ui.flip, c"setEnabled:" => (), flag(enabled) => ObjcBool);
        let title = if arrange::is_open() {
            c"Done choosing icons"
        } else {
            ARRANGE_TITLE
        };
        send!(ui.arrange, c"setTitle:" => (), text(title) => Id);
        send!(ui.arrange, c"setEnabled:" => (), flag(enabled) => ObjcBool);
        let can_keep = enabled && v.layout != Layout::Visible;
        send!(ui.keep_shown, c"setEnabled:" => (), flag(can_keep) => ObjcBool);
    }
}

const ICON_KEY: &CStr = c"MenuNookIcon.v2";
const TINT_KEY: &CStr = c"MenuNookTint.v2";
const PROFILE_KEY: &CStr = c"MenuNookProfile.v2";
const ORGANIZER_KEY: &CStr = c"ArkiesOrganizer.v5";
const REHIDE_KEY: &CStr = c"ArkiesRehide.v5";
const HOVER_KEY: &CStr = c"ArkiesHover.v5";
const TOGGLE_NAME: &CStr = c"Arkies.Toggle.v5";
const DIVIDER_NAME: &CStr = c"Arkies.Divider.v5";
const DIVIDER_VISIBLE_KEY: &CStr = c"NSStatusItem VisibleCC Arkies.Divider.v5";
const ARRANGE_TITLE: &CStr = c"Choose icons to keep outside\u{2026}";
const BESIDE: f64 = 0.01;
const REHIDE_TAG: isize = 700;
// Let macOS finish placing new items before measuring or moving them.
const SETTLE_SECONDS: f64 = 1.0;
const HOVER_SECONDS: f64 = 1.5;

unsafe fn load_appearance() -> Appearance {
    unsafe {
        Appearance {
            icon: Icon::decode(preference(ICON_KEY, Icon::default() as isize)),
            tint: Tint::decode(preference(TINT_KEY, 0)),
            profile: Profile::decode(preference(PROFILE_KEY, 0)),
        }
    }
}

unsafe fn save_appearance(prefs: Appearance) {
    unsafe {
        save_preference(ICON_KEY, prefs.icon as isize);
        save_preference(TINT_KEY, prefs.tint as isize);
        save_preference(PROFILE_KEY, prefs.profile as isize);
    }
}

extern "C" fn style(_: Id, _: Sel, sender: Id) {
    // SAFETY: sender is one of the NSMenuItems created in add_choices, and
    // the callback and preferences are used on AppKit's main thread.
    unsafe {
        let tag = send!(sender, c"tag" => isize);
        let next = change(|r| {
            match tag {
                100..=110 => r.appearance.icon = Icon::decode(tag - 100),
                200..=202 => r.appearance.tint = Tint::decode(tag - 200),
                300..=302 => r.appearance.profile = Profile::decode(tag - 300),
                400 => r.appearance = Appearance::default(),
                _ => {}
            }
            r.appearance
        });
        if let Some(prefs) = next {
            save_appearance(prefs);
            render();
        }
    }
}

unsafe fn add_choices<const N: usize>(
    menu: Id,
    name: &CStr,
    labels: [&CStr; N],
    tag: isize,
    target: Id,
) -> [Id; N] {
    unsafe {
        let container = add_item(menu, name, c"styleChoice:", c"", target);
        let submenu = send!(class(c"NSMenu"), c"new" => Id);
        send!(submenu, c"setAutoenablesItems:" => (), flag(false) => ObjcBool);
        let items = std::array::from_fn(|idx| {
            let choice = add_item(submenu, labels[idx], c"styleChoice:", c"", target);
            send!(choice, c"setTag:" => (), tag + idx as isize => isize);
            choice
        });
        send!(container, c"setSubmenu:" => (), submenu => Id);
        send!(submenu, c"release" => ());
        items
    }
}

unsafe fn retire_timer(timer: Id) {
    if !timer.is_null() {
        unsafe {
            send!(timer, c"invalidate" => ());
            send!(timer, c"release" => ());
        }
    }
}

/// Replaces the one pending show/hide timer. None only cancels it.
fn schedule(next: Option<(f64, &CStr)>) {
    let Some(ui) = ui() else { return };
    unsafe {
        let timer = next.map_or(NIL, |(seconds, action)| {
            start_timer(seconds, ui.target, action, false)
        });
        if let Some(old) = change(|r| std::mem::replace(&mut r.timer, timer)) {
            retire_timer(old);
        }
    }
}

fn dispatch(event: Event) {
    change(|r| {
        r.state.dispatch(event);
    });
    render();
}

/// Shrinks the 16 points that macOS adds around an item to one, so that the
/// divider leaves no gap while icons show. With none at all, the divider loses
/// its place. Setting an item's length puts the padding back, so call this after.
/// If macOS ever lays items out differently, only the small gap returns.
unsafe fn remove_padding(button: Id) {
    const WIDTH: isize = 7;
    unsafe {
        let content = send!(send!(button, c"window" => Id), c"contentView" => Id);
        let holder = send!(button, c"superview" => Id);
        if content.is_null() || holder.is_null() {
            return;
        }
        let all = send!(content, c"constraints" => Id);
        for i in 0..send!(all, c"count" => usize) {
            let rule = send!(all, c"objectAtIndex:" => Id, i => usize);
            if send!(rule, c"firstAttribute" => isize) == WIDTH
                && send!(rule, c"firstItem" => Id) == content
                && send!(rule, c"secondItem" => Id) == holder
            {
                send!(rule, c"setConstant:" => (), 1.0 => f64);
            }
        }
    }
}

/// Hiding moves everything left of the divider. Never do that to our own icon.
unsafe fn divider_is_left(ui: Ui) -> bool {
    unsafe { divider_gap(ui) }.is_some_and(|(left, _)| left >= 0.0)
}

/// From the divider's left and right edges to the left edge of our icon.
unsafe fn divider_gap(ui: Ui) -> Option<(f64, f64)> {
    unsafe {
        let frame = |button: Id| {
            let window = send!(button, c"window" => Id);
            (!window.is_null()).then(|| rect_of(window, c"frame"))
        };
        let (divider, toggle) = (frame(ui.divider_button)?, frame(ui.toggle_button)?);
        let left = toggle.origin.x - divider.origin.x;
        Some((left, left - divider.size.width))
    }
}

/// Opens the guide for moving icons in or out of Arkies, or finishes with it.
extern "C" fn arrange_icons(_: Id, _: Sel, _: Id) {
    let Some(v) = view() else { return };
    if v.ui.divider.is_null() {
        return;
    }
    if arrange::is_open() {
        hide_icons();
        return;
    }
    stats_items::close();
    keep_shown(NIL, NIL, NIL);
    let outside = unsafe { icons_outside(v.ui) };
    change(|r| r.outside = outside);
    unsafe { arrange::open(v.ui) };
    render();
}

/// How many menu bar items are to the right of our icon.
unsafe fn icons_outside(ui: Ui) -> usize {
    let window = unsafe { send!(ui.toggle_button, c"window" => Id) };
    if window.is_null() {
        return 0;
    }
    let ours = unsafe { rect_of(window, c"frame") };
    let edge = ours.origin.x + ours.size.width - 2.0;
    let items = crate::darwin::menu_bar_items();
    items.into_iter().filter(|(x, _)| *x >= edge).count()
}

/// Saves where our icon is now, measured from the right like macOS does. Without
/// this, Arkies would start at the far right and take in the icons that the user
/// moved outside.
unsafe fn save_our_place(ui: Ui) {
    unsafe {
        let window = send!(ui.toggle_button, c"window" => Id);
        let screen = send!(window, c"screen" => Id);
        if window.is_null() || screen.is_null() {
            return;
        }
        let (ours, screen) = (rect_of(window, c"frame"), rect_of(screen, c"frame"));
        // Just beyond the nearest icon outside. Further left, icons inside with an
        // old saved place could come out after a restart.
        const MARGIN: f64 = 4.0;
        let right_edge = ours.origin.x + ours.size.width;
        let place = screen.origin.x + screen.size.width - right_edge + MARGIN;
        let defaults = send!(class(c"NSUserDefaults"), c"standardUserDefaults" => Id);
        send!(defaults, c"setDouble:forKey:" => (), place => f64, text(&place_key(TOGGLE_NAME)) => Id);
        send!(defaults, c"setDouble:forKey:" => (), place + BESIDE => f64, text(&place_key(DIVIDER_NAME)) => Id);
    }
}

fn hide_icons() {
    let Some(v) = view() else { return };
    if v.ui.divider.is_null() || v.layout == Layout::Hidden {
        return;
    }
    if arrange::must_warn() {
        return;
    }
    let arranged = arrange::close();
    let moved = change(|r| std::mem::take(&mut r.moved)) == Some(true);
    let changed = arranged && Some(unsafe { icons_outside(v.ui) }) != change(|r| r.outside);
    if moved || changed {
        unsafe { save_our_place(v.ui) };
    }
    if arranged || moved {
        render();
        // An icon dropped between the divider and our icon would never hide, so
        // put the divider right beside our icon again.
        const TOUCHING: f64 = 3.0;
        if unsafe { divider_gap(v.ui) }.is_none_or(|(_, gap)| gap.abs() > TOUCHING) {
            unsafe {
                remove_divider();
                add_divider();
            }
            render();
            schedule(Some((SETTLE_SECONDS, c"hideIcons:")));
            return;
        }
    }
    let in_place = unsafe { divider_is_left(v.ui) };
    if in_place {
        change(|r| r.misplaced = false);
        schedule(None);
        stats_items::close();
        dispatch(Event::Hide);
    } else if !v.misplaced {
        // Put the divider back beside our icon once, then try again.
        change(|r| r.misplaced = true);
        unsafe {
            remove_divider();
            add_divider();
            stats_items::place_again(v.ui);
        }
        schedule(Some((SETTLE_SECONDS, c"hideIcons:")));
    } else {
        schedule(None);
        dispatch(Event::Show);
    }
}

fn show_icons(seconds: f64) {
    let Some(v) = view() else { return };
    if v.ui.divider.is_null() || v.layout != Layout::Hidden {
        return;
    }
    dispatch(Event::Peek);
    schedule(Some((seconds, c"hideTimer:")));
}

extern "C" fn toggle_icons(_: Id, _: Sel, _: Id) {
    let Some(v) = view() else { return };
    if v.layout != Layout::Hidden {
        // A click is a fresh request, so allow one more divider repair.
        change(|r| r.misplaced = false);
        hide_icons();
    } else if v.rehide > 0 {
        show_icons(v.rehide as f64);
    } else {
        keep_shown(NIL, NIL, NIL);
    }
}

extern "C" fn toggle_click(_: Id, _: Sel, button: Id) {
    let Some(v) = view() else { return };
    if unsafe { command_is_down() } {
        return; // The user is moving our icon, not clicking it.
    }
    stats_items::close();
    if v.ui.divider.is_null() || unsafe { wants_menu() } {
        unsafe { pop_menu(v.ui.toggle, button) };
    } else {
        toggle_icons(NIL, NIL, NIL);
    }
}

extern "C" fn hide_action(_: Id, _: Sel, _: Id) {
    hide_icons();
}

extern "C" fn keep_shown(_: Id, _: Sel, _: Id) {
    schedule(None);
    dispatch(Event::Show);
}

extern "C" fn hide_timer(_: Id, _: Sel, timer: Id) {
    if change(|r| r.timer == timer && r.state.layout() == Layout::Peek) != Some(true) {
        return;
    }
    // Do not pull an icon away while the user is on it or in its menu.
    if unsafe { pointer_in_menu_bar() }
        || crate::darwin::menu_is_open()
        || stats_items::open_module().is_some()
    {
        schedule(Some((1.0, c"hideTimer:")));
    } else {
        hide_icons();
    }
}

unsafe fn pointer_in_menu_bar() -> bool {
    unsafe {
        let p = send!(class(c"NSEvent"), c"mouseLocation" => Point);
        let screens = send!(class(c"NSScreen"), c"screens" => Id);
        let count = send!(screens, c"count" => usize);
        (0..count).any(|i| {
            let screen = send!(screens, c"objectAtIndex:" => Id, i => usize);
            let (all, usable) = (rect_of(screen, c"frame"), rect_of(screen, c"visibleFrame"));
            let top = all.origin.y + all.size.height;
            let bar = (top - usable.origin.y - usable.size.height).max(24.0);
            p.x >= all.origin.x
                && p.x <= all.origin.x + all.size.width
                && p.y >= top - bar
                && p.y <= top
        })
    }
}

// A block without captured values, as the Objective-C block ABI lays it out.
#[repr(C)]
struct Block {
    isa: *const c_void,
    flags: i32,
    reserved: i32,
    invoke: extern "C" fn(*const Block, Id),
    descriptor: &'static [usize; 2],
}
// SAFETY: immutable, and AppKit calls it on the main thread.
unsafe impl Sync for Block {}
extern "C" {
    static _NSConcreteGlobalBlock: c_void;
}
static MOUSE_BLOCK: Block = Block {
    isa: &raw const _NSConcreteGlobalBlock,
    flags: 1 << 28, // BLOCK_IS_GLOBAL
    reserved: 0,
    invoke: mouse_event,
    descriptor: &[0, size_of::<Block>()],
};

/// Pointer moves and clicks in other apps. Their content is not available.
extern "C" fn mouse_event(_: *const Block, event: Id) {
    const MOVED: usize = 5;
    unsafe {
        if send!(event, c"type" => usize) != MOVED {
            if command_is_down() && pointer_in_menu_bar() {
                change(|r| r.moved = true); // Command-drag moves an icon.
            }
            stats_items::close();
        } else if view().is_some_and(|v| v.layout == Layout::Hidden) && pointer_in_menu_bar() {
            show_icons(HOVER_SECONDS);
        }
    }
}

/// Watches pointer movement only while show-on-hover is on.
unsafe fn watch_mouse(hover: bool) {
    const CLICKS: u64 = 1 << 1 | 1 << 3;
    const MOVES: u64 = 1 << 5;
    let mask = if hover { CLICKS | MOVES } else { CLICKS };
    unsafe {
        let monitor = send!(class(c"NSEvent"),
            c"addGlobalMonitorForEventsMatchingMask:handler:" => Id,
            mask => u64, &raw const MOUSE_BLOCK => *const Block);
        if !monitor.is_null() {
            send!(monitor, c"retain" => Id);
        }
        if let Some(old) = change(|r| std::mem::replace(&mut r.monitor, monitor)) {
            if !old.is_null() {
                send!(class(c"NSEvent"), c"removeMonitor:" => (), old => Id);
                send!(old, c"release" => ());
            }
        }
    }
}

extern "C" fn change_hover(_: Id, _: Sel, sender: Id) {
    unsafe {
        let hover = send!(sender, c"state" => isize) == 1;
        change(|r| r.hover = hover);
        save_preference(HOVER_KEY, isize::from(hover));
        watch_mouse(hover);
    }
    render();
}

extern "C" fn rehide_choice(_: Id, _: Sel, sender: Id) {
    let index = unsafe { send!(sender, c"tag" => isize) } - REHIDE_TAG;
    let choice = usize::try_from(index)
        .ok()
        .and_then(|i| REHIDE_CHOICES.get(i));
    if let Some(&seconds) = choice {
        change(|r| r.rehide = seconds);
        unsafe { save_preference(REHIDE_KEY, seconds) };
        render();
    }
}

extern "C" fn settings(_: Id, _: Sel, _: Id) {
    // SAFETY: AppKit target action on the main thread; only opens the registered
    // System Settings application. The user makes any changes there.
    unsafe {
        let workspace = send!(class(c"NSWorkspace"), c"sharedWorkspace" => Id);
        let url = send!(workspace, c"URLForApplicationWithBundleIdentifier:" => Id,
            text(c"com.apple.systempreferences") => Id);
        if !url.is_null() {
            let _ = send!(workspace, c"openURL:" => ObjcBool, url => Id);
        }
    }
}

/// A starting place just left of the divider, so inside Arkies.
unsafe fn inside_place() -> f64 {
    unsafe {
        let defaults = send!(class(c"NSUserDefaults"), c"standardUserDefaults" => Id);
        let saved = |name: &CStr| {
            let key = place_key(name);
            send!(defaults, c"doubleForKey:" => f64, text(&key) => Id)
        };
        saved(DIVIDER_NAME).max(saved(TOGGLE_NAME) + 1.0) + 1.0
    }
}

unsafe fn add_divider() {
    let Some(ui) = ui() else { return };
    unsafe {
        // Just left of our icon, wherever the user has put it. A whole step could
        // tie with another icon there, and the divider would land beyond it.
        let defaults = send!(class(c"NSUserDefaults"), c"standardUserDefaults" => Id);
        let key = place_key(TOGGLE_NAME);
        let toggle = send!(defaults, c"doubleForKey:" => f64, text(&key) => Id);
        // If Arkies quit while the divider was out of the menu bar, macOS saved it
        // as not visible. Restored like that, it loses its place and goes to the
        // far left, where it hides nothing.
        send!(defaults, c"removeObjectForKey:" => (), text(DIVIDER_VISIBLE_KEY) => Id);
        if let Some((item, button)) = new_status_item(ui.bar, DIVIDER_NAME, toggle + BESIDE) {
            // Blank: it only marks where the hidden icons start.
            send!(button, c"setTitle:" => (), text(c"") => Id);
            send!(button, c"setAccessibilityElement:" => (), flag(false) => ObjcBool);
            change(|r| {
                r.ui.divider = item;
                r.ui.divider_button = button;
            });
        }
    }
}

unsafe fn remove_divider() {
    let old = change(|r| {
        r.ui.divider_button = NIL;
        (r.ui.bar, std::mem::replace(&mut r.ui.divider, NIL))
    });
    if let Some((bar, divider)) = old {
        if !divider.is_null() {
            unsafe { remove_status_item(bar, divider) };
        }
    }
}

extern "C" fn change_organizer(_: Id, _: Sel, sender: Id) {
    unsafe {
        let enable = send!(sender, c"state" => isize) == 1;
        let Some((true, ui)) = change(|r| (r.organizer_available, r.ui)) else {
            return;
        };
        if enable != ui.divider.is_null() {
            return;
        }
        save_preference(ORGANIZER_KEY, isize::from(enable));
        change(|r| r.misplaced = false);
        arrange::close();
        keep_shown(NIL, NIL, NIL);
        if enable {
            add_divider();
            stats_items::place_again(ui);
            schedule(Some((SETTLE_SECONDS, c"hideIcons:")));
        } else {
            remove_divider();
        }
        render();
        apps::show();
    }
}

extern "C" fn quit(_: Id, _: Sel, _: Id) {
    if let Some(ui) = ui() {
        unsafe {
            send!(ui.app, c"terminate:" => (), ui.target => Id);
        }
    }
}

extern "C" fn cleanup(_: Id, _: Sel, _: Id) {
    system_panel::shutdown();
    // macOS takes our items away when the process ends, which brings the other
    // icons back. Removing them here would lose their saved places.
    schedule(None);
}

unsafe fn register_target() -> Result<Id, &'static str> {
    unsafe {
        let target_type = objc_allocateClassPair(class(c"NSObject"), c"ArkiesActions".as_ptr(), 0);
        if target_type.is_null() {
            return Err("could not allocate the menu action target");
        }
        let methods: &[(&CStr, Implementation)] = &[
            (c"toggleClick:", toggle_click),
            (c"toggleIcons:", toggle_icons),
            (c"hideIcons:", hide_action),
            (c"hideTimer:", hide_timer),
            (c"keepShown:", keep_shown),
            (c"arrangeIcons:", arrange_icons),
            (c"watchIcons:", arrange::watch),
            (c"scanItems:", apps::scan_action),
            (c"itemsReady:", apps::ready),
            (c"flipItem:", apps::flip),
            (c"startMove:", apps::start_move),
            (c"allowAccess:", apps::allow),
            (c"checkAccess:", apps::check_access),
            (c"workTick:", window::work_tick),
            (c"openWorkTime:", window::open_work),
            (c"workClick:", work_panel::click),
            (c"workChoice:", work_panel::choice),
            (c"changeHover:", change_hover),
            (c"changeLogin:", window::change_login),
            (c"styleChoice:", style),
            (c"quitNook:", quit),
            (c"openSettings:", settings),
            (c"openArkies:", window::open),
            (
                c"applicationDidFinishLaunching:",
                window::did_finish_launching,
            ),
            (c"changeOrganizer:", change_organizer),
            (c"rehideChoice:", rehide_choice),
            (c"showPage:", window::show_page),
            (c"awakeOption:", window::awake_option),
            (c"windowAwake:", window::awake),
            (c"willQuit:", cleanup),
            (c"systemTick:", system_panel::timer_tick),
            (c"systemAwake:", system_panel::awake_choice_action),
            (c"moduleChoice:", system_panel::module_action),
            (c"statsClick:", stats_items::click),
            (c"popoverDidClose:", stats_items::did_close),
        ];
        for (name, function) in methods {
            if class_addMethod(
                target_type,
                selector(name),
                *function as *const c_void,
                c"v@:@".as_ptr(),
            ) == flag(false)
            {
                objc_disposeClassPair(target_type);
                return Err("could not register a menu action");
            }
        }
        #[cfg(target_arch = "aarch64")]
        let reopen_types = c"B@:@B";
        #[cfg(target_arch = "x86_64")]
        let reopen_types = c"c@:@c";
        if class_addMethod(
            target_type,
            selector(c"applicationShouldHandleReopen:hasVisibleWindows:"),
            window::reopen as *const c_void,
            reopen_types.as_ptr(),
        ) == flag(false)
        {
            objc_disposeClassPair(target_type);
            return Err("could not register the reopen action");
        }
        objc_registerClassPair(target_type);
        Ok(send!(target_type, c"new" => Id))
    }
}

pub fn run() -> Result<(), &'static str> {
    // SAFETY: run is called once from the program entry point on the main
    // thread. The outer pool covers setup; AppKit manages per-event pools.
    unsafe {
        let pool = send!(class(c"NSAutoreleasePool"), c"new" => Id);
        let result = run_in_pool();
        send!(pool, c"drain" => ());
        result
    }
}

unsafe fn run_in_pool() -> Result<(), &'static str> {
    unsafe {
        let app = send!(class(c"NSApplication"), c"sharedApplication" => Id);
        if app.is_null() {
            return Err("AppKit did not create the application object");
        }
        let bar = send!(class(c"NSStatusBar"), c"systemStatusBar" => Id);
        let target = register_target()?;
        let process = send!(class(c"NSProcessInfo"), c"processInfo" => Id);
        let settings_only = send!(process, c"isOperatingSystemAtLeastVersion:" => ObjcBool,
            OsVersion { major: 27, minor: 0, patch: 0 } => OsVersion)
            == flag(true);
        if target.is_null() {
            return Err("could not create the action target");
        }
        // Right of the divider; stats kept outside Arkies go further right.
        let (toggle, toggle_button) = new_status_item(bar, TOGGLE_NAME, 6.0).unwrap_or((NIL, NIL));
        send!(toggle_button, c"setTarget:" => (), target => Id);
        send!(toggle_button, c"setAction:" => (), selector(c"toggleClick:") => Sel);
        // Act on the press, not the release, so that the icons feel immediate.
        const PRESSES: u64 = 1 << 1 | 1 << 3;
        let _ = send!(toggle_button, c"sendActionOn:" => isize, PRESSES => u64);

        // Kept for the life of the app and attached only while it is open.
        let menu = send!(class(c"NSMenu"), c"new" => Id);
        send!(menu, c"setAutoenablesItems:" => (), flag(false) => ObjcBool);
        add_item(menu, c"Open Arkies…", c"openArkies:", c",", target);
        let (flip, keep, arrange) = if settings_only {
            let note = add_item(
                menu,
                c"Hiding icons needs macOS 26 or earlier",
                c"openSettings:",
                c"",
                target,
            );
            send!(note, c"setEnabled:" => (), flag(false) => ObjcBool);
            (NIL, NIL, NIL)
        } else {
            (
                add_item(menu, c"Show icons", c"toggleIcons:", c"", target),
                add_item(menu, c"Keep icons visible", c"keepShown:", c"", target),
                add_item(menu, ARRANGE_TITLE, c"arrangeIcons:", c"", target),
            )
        };
        apps::install(menu, target);
        let separator = send!(class(c"NSMenuItem"), c"separatorItem" => Id);
        send!(menu, c"addItem:" => (), separator => Id);
        let icons = add_choices(
            menu,
            c"Icon",
            [
                c"Split",
                c"Ellipsis",
                c"Chevron",
                c"Text",
                c"Sunglasses",
                c"Arrow",
                c"Door",
                c"Dot",
                c"Ice Cube",
                c"Infinity",
                c"Bat",
            ],
            100,
            target,
        );
        let [e, f, g] = add_choices(
            menu,
            c"Color",
            [c"Automatic", c"Mint", c"Amber"],
            200,
            target,
        );
        let [h, i, j] = add_choices(
            menu,
            c"Icon Size",
            [c"Medium", c"Small", c"Large"],
            300,
            target,
        );
        let reset_style = add_item(menu, c"Reset Icon Style", c"styleChoice:", c"", target);
        send!(reset_style, c"setTag:" => (), 400_isize => isize);
        let separator = send!(class(c"NSMenuItem"), c"separatorItem" => Id);
        send!(menu, c"addItem:" => (), separator => Id);
        add_item(
            menu,
            c"Open System Settings…",
            c"openSettings:",
            c"",
            target,
        );
        system_panel::install(menu, target);
        let separator = send!(class(c"NSMenuItem"),c"separatorItem"=>Id);
        send!(menu,c"addItem:"=>(),separator=>Id);
        add_item(menu, c"Quit Arkies", c"quitNook:", c"q", target);

        let ui = Ui {
            app,
            bar,
            menu,
            toggle,
            toggle_button,
            divider: NIL,
            divider_button: NIL,
            target,
            flip,
            keep_shown: keep,
            arrange,
            style_items: [
                icons[0], icons[1], icons[2], icons[3], icons[4], icons[5], icons[6], icons[7],
                icons[8], icons[9], icons[10], e, f, g, h, i, j,
            ],
        };
        let center = send!(class(c"NSNotificationCenter"), c"defaultCenter" => Id);
        send!(center, c"addObserver:selector:name:object:" => (), target => Id,
            selector(c"willQuit:") => Sel, NSApplicationWillTerminateNotification => Id, app => Id);
        let available = !settings_only && !toggle_button.is_null();
        let hover = preference(HOVER_KEY, 0) != 0;
        RUNTIME.with(|slot| {
            *slot.borrow_mut() = Some(Runtime {
                ui,
                organizer_available: available,
                state: Controller::default(),
                appearance: load_appearance(),
                rehide: rehide_seconds(preference(REHIDE_KEY, DEFAULT_REHIDE_SECONDS)),
                hover,
                misplaced: false,
                moved: false,
                outside: 0,
                timer: NIL,
                monitor: NIL,
            })
        });
        stats_items::install(target)?;
        stats_items::sync(ui);
        work_panel::sync(ui);
        window::install(ui, available)?;
        arrange::install(ui);
        watch_mouse(hover);
        send!(app, c"setDelegate:" => (), target => Id);
        if available && preference(ORGANIZER_KEY, 1) != 0 {
            add_divider();
            schedule(Some((SETTLE_SECONDS, c"hideIcons:")));
        }
        render();
        let timer = start_timer(2.0 * SETTLE_SECONDS, target, c"scanItems:", false);
        send!(timer, c"release" => ()); // The run loop keeps it.
        send!(app, c"run" => ());
        Ok(())
    }
}

/// Draws the stats items and panels to image files without opening the app.
pub fn snapshot(folder: &str) -> Result<(), &'static str> {
    // SAFETY: called once from the program entry point on the main thread.
    unsafe {
        let pool = send!(class(c"NSAutoreleasePool"), c"new" => Id);
        send!(class(c"NSApplication"), c"sharedApplication" => Id);
        let target = register_target()?;
        let menu = send!(class(c"NSMenu"), c"new" => Id);
        system_panel::install(menu, target);
        for _ in 0..12 {
            std::thread::sleep(std::time::Duration::from_millis(250));
            system_panel::timer_tick(target, NIL, NIL);
        }
        stats_items::snapshot(folder);
        system_panel::shutdown();
        send!(pool, c"drain" => ());
        Ok(())
    }
}
