//! A small guide under the Arkies icon for choosing which icons stay outside.
//! The user moves the icons with macOS's own Command-drag, so Arkies needs no
//! permission. It only shows the icons, waits, and then hides the rest.
#![deny(unsafe_op_in_unsafe_fn)]
use super::{
    class,
    draw::rect,
    flag, objc_msgSend, rect_of, retire_timer, selector, start_timer, text,
    theme::{self, QUIET, TEXT},
    window::{button, label, Button},
    Id, ObjcBool, Rect, Sel, Ui, NIL,
};
use arkies::IconCount;
use std::{cell::Cell, ffi::CStr, time::Instant};

const WIDTH: f64 = 340.0;
const HEIGHT: f64 = 164.0;
const EDGE: f64 = 18.0;

thread_local! {
    static GUIDE: Cell<Id> = const { Cell::new(NIL) };
    /// The title, three lines and settings button.
    static PARTS: Cell<[Id; 5]> = const { Cell::new([NIL; 5]) };
    static COUNT: Cell<IconCount> = Cell::new(IconCount::default());
    /// When the warning about a missing icon came up.
    static WARNED: Cell<Option<Instant>> = const { Cell::new(None) };
    static TIMER: Cell<Id> = const { Cell::new(NIL) };
}

const HELP: [&CStr; 4] = [
    c"Hold \u{2318} and drag an icon along the menu bar",
    c"Right of the Arkies icon: always visible.",
    c"Left of the Arkies icon: hidden with the others.",
    c"Do not drop it below the menu bar. macOS removes it.",
];
const MISSING: [&CStr; 4] = [
    c"An icon left the menu bar",
    c"macOS removes icons dropped below the bar.",
    c"Turn it on again in System Settings, Menu Bar.",
    c"If you just quit an app, choose Done.",
];

pub(super) unsafe fn install(ui: Ui) {
    unsafe {
        let view = send!(class(theme::PAGE), c"alloc" => Id);
        let view = send!(view, c"initWithFrame:" => Id, rect(0., 0., WIDTH, HEIGHT) => Rect);
        theme::fill_background(view);
        let inner = WIDTH - 2.0 * EDGE;
        let mut parts = [NIL; 5];
        for (i, y) in [16., 44., 64., 84.].into_iter().enumerate() {
            let strong = i == 0;
            let font = theme::body_font(if strong { 14. } else { 12. }, strong);
            let color = if strong { TEXT } else { QUIET };
            let area = rect(EDGE - 2., y, inner + 8., 18.);
            parts[i] = label(view, area, HELP[i], font, color);
        }
        let add = |x: f64, width: f64, kind, title, action| {
            let area = rect(x, 116., width, 32.);
            let tag = 0;
            button(
                ui,
                view,
                area,
                Button {
                    kind,
                    title,
                    action,
                    tag,
                },
            )
        };
        add(EDGE, 100., theme::PRIMARY, c"Done", c"hideIcons:");
        parts[4] = add(
            EDGE + 110.,
            130.,
            theme::SECONDARY,
            c"Open Settings",
            c"openSettings:",
        );
        PARTS.set(parts);
        let controller = send!(class(c"NSViewController"), c"new" => Id);
        send!(controller, c"setView:" => (), view => Id);
        send!(view, c"release" => ());
        // Kept until Arkies quits. It stays open while the user drags icons.
        let guide = send!(class(c"NSPopover"), c"new" => Id);
        send!(guide, c"setContentViewController:" => (), controller => Id);
        send!(controller, c"release" => ());
        send!(guide, c"setBehavior:" => (), 0_isize => isize); // Closed by us only.
        send!(guide, c"setAnimates:" => (), flag(false) => ObjcBool);
        theme::make_dark(guide);
        GUIDE.set(guide);
    }
}

pub(super) fn is_open() -> bool {
    let guide = GUIDE.get();
    !guide.is_null() && unsafe { send!(guide, c"isShown" => ObjcBool) } == flag(true)
}

/// Shows the instructions, or what to do about a missing icon.
unsafe fn show(missing: bool) {
    let parts = PARTS.get();
    let lines = if missing { MISSING } else { HELP };
    unsafe {
        for (part, line) in parts.into_iter().zip(lines) {
            send!(part, c"setStringValue:" => (), text(line) => Id);
        }
        send!(parts[4], c"setHidden:" => (), flag(!missing) => ObjcBool);
    }
}

fn is_missing() -> bool {
    let mut count = COUNT.get();
    let missing = count.is_missing(crate::darwin::menu_bar_items().len());
    COUNT.set(count);
    missing
}

pub(super) unsafe fn open(ui: Ui) {
    const BELOW: usize = 1;
    COUNT.set(IconCount::default());
    WARNED.set(None);
    unsafe {
        show(false);
        send!(GUIDE.get(), c"showRelativeToRect:ofView:preferredEdge:" => (),
            rect_of(ui.toggle_button, c"bounds") => Rect, ui.toggle_button => Id, BELOW => usize);
        retire_timer(TIMER.replace(start_timer(0.4, ui.target, c"watchIcons:", true)));
    }
}

pub(super) extern "C" fn watch(_: Id, _: Sel, _: Id) {
    // An icon that is being dragged can be missing for a moment.
    let dragging = unsafe { send!(class(c"NSEvent"), c"pressedMouseButtons" => usize) } != 0;
    if dragging {
        return;
    }
    update_warning();
}

fn update_warning() {
    let missing = is_missing();
    if missing != WARNED.get().is_some() {
        WARNED.set(missing.then(Instant::now));
        unsafe { show(missing) };
    }
}

/// True while a warning is too new to have been read, so Done must wait.
pub(super) fn must_warn() -> bool {
    const READING_SECONDS: f64 = 1.5;
    if !is_open() {
        return false;
    }
    update_warning();
    WARNED
        .get()
        .is_some_and(|since| since.elapsed().as_secs_f64() < READING_SECONDS)
}

/// Returns whether the guide was open.
pub(super) fn close() -> bool {
    let open = is_open();
    unsafe {
        retire_timer(TIMER.replace(NIL));
        if open {
            send!(GUIDE.get(), c"close" => ());
        }
    }
    open
}
