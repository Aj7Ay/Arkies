//! The look of the Arkies window: a night skyline and a red searchlight.
//! Buttons stay real NSButtons, so keyboard and VoiceOver still work.
#![deny(unsafe_op_in_unsafe_fn)]
use super::{
    apps, class, work_panel, class_addMethod,
    draw::{rect, Canvas, Color, MEDIUM, REGULAR, SEMIBOLD},
    flag, load_icon, objc_allocateClassPair, objc_msgSend, objc_registerClassPair, rect_of,
    selector, stats_items, system_panel, text, Id, ObjcBool, Point, Rect, Sel, Size, NIL,
};
use arkies::{
    appearance::{Icon, Tint},
    system::Module,
};
use std::ffi::{c_void, CStr, CString};

pub const SIDEBAR: f64 = 190.0;
pub const HEIGHT: f64 = 540.0;
pub const TEXT: Color = Color::Rgb(0xf2f3ee, 1.0);
pub const QUIET: Color = Color::Rgb(0xa3abb5, 1.0);
/// Selected and turned on. White text on it has a contrast above 4.5.
const RED: Color = Color::Rgb(0xd3202c, 1.0);
/// For thin marks on dark surfaces, where the fill red is too dim.
const BRIGHT_RED: Color = Color::Rgb(0xff5860, 1.0);
const NIGHT: Color = Color::Rgb(0x11141a, 1.0);
const RAISED: Color = Color::Rgb(0x1d222b, 1.0);
const RAISED_HOVER: Color = Color::Rgb(0x272e39, 1.0);
const EDGE: Color = Color::Rgb(0x363f4c, 1.0);
const WHITE: Color = Color::Rgb(0xffffff, 1.0);
const BLACK: Color = Color::Rgb(0x0b0d11, 1.0);

const C: Canvas = Canvas {
    dark: true,
    live: true,
};

/// Each kind is an NSButton subclass that differs only in its drawing.
pub const SWITCH: &CStr = c"ArkiesSwitch";
pub const CHIP: &CStr = c"ArkiesChip";
pub const ICON_TILE: &CStr = c"ArkiesIconTile";
pub const STAT_TILE: &CStr = c"ArkiesStatTile";
pub const WORK_VIEW: &CStr = c"ArkiesWorkView";
pub const APP_TILE: &CStr = c"ArkiesAppTile";
pub const NAV: &CStr = c"ArkiesNav";
pub const PRIMARY: &CStr = c"ArkiesPrimary";
pub const SECONDARY: &CStr = c"ArkiesSecondary";
pub const PAGE: &CStr = c"ArkiesPage";
pub const BACKDROP: &CStr = c"ArkiesBackdrop";

type Draw = extern "C" fn(Id, Sel, Rect);

/// Uses the dark appearance where macOS has one (10.14 and later).
pub unsafe fn make_dark(target: Id) {
    unsafe {
        let dark = send!(class(c"NSAppearance"), c"appearanceNamed:" => Id,
            text(c"NSAppearanceNameDarkAqua") => Id);
        if !dark.is_null() {
            send!(target, c"setAppearance:" => (), dark => Id);
        }
    }
}

extern "C" fn yes(_: Id, _: Sel) -> ObjcBool {
    flag(true)
}
extern "C" fn no(_: Id, _: Sel) -> ObjcBool {
    flag(false)
}
extern "C" fn redraw(view: Id, _: Sel, _: Id) {
    unsafe { send!(view, c"setNeedsDisplay:" => (), flag(true) => ObjcBool) };
}

pub unsafe fn install() -> Result<(), &'static str> {
    #[cfg(target_arch = "aarch64")]
    let bool_types = c"B@:";
    #[cfg(target_arch = "x86_64")]
    let bool_types = c"c@:";
    let kinds: [(&CStr, &CStr, Option<Draw>); 11] = [
        (SWITCH, c"NSButton", Some(draw_switch)),
        (CHIP, c"NSButton", Some(draw_chip)),
        (ICON_TILE, c"NSButton", Some(draw_icon_tile)),
        (STAT_TILE, c"NSButton", Some(draw_stat_tile)),
        (APP_TILE, c"NSButton", Some(draw_app_tile)),
        (WORK_VIEW, c"NSView", Some(draw_work)),
        (NAV, c"NSButton", Some(draw_nav)),
        (PRIMARY, c"NSButton", Some(draw_primary)),
        (SECONDARY, c"NSButton", Some(draw_secondary)),
        (PAGE, c"NSView", None),
        (BACKDROP, c"NSView", Some(draw_backdrop)),
    ];
    unsafe {
        for (name, parent, draw) in kinds {
            let kind = objc_allocateClassPair(class(parent), name.as_ptr(), 0);
            if kind.is_null() {
                return Err("could not create the window controls");
            }
            let mut ok = true;
            let mut method = |name: &CStr, imp: *const c_void, types: &CStr| {
                ok &= class_addMethod(kind, selector(name), imp, types.as_ptr()) != flag(false);
            };
            method(c"isFlipped", yes as *const c_void, bool_types);
            if let Some(draw) = draw {
                method(
                    c"drawRect:",
                    draw as *const c_void,
                    c"v@:{CGRect={CGPoint=dd}{CGSize=dd}}",
                );
                method(c"wantsUpdateLayer", no as *const c_void, bool_types);
                method(c"mouseEntered:", redraw as *const c_void, c"v@:@");
                method(c"mouseExited:", redraw as *const c_void, c"v@:@");
            }
            if !ok {
                return Err("could not set up the window controls");
            }
            objc_registerClassPair(kind);
        }
        Ok(())
    }
}

/// Redraws a control when the pointer enters or leaves it.
pub unsafe fn track_pointer(view: Id) {
    const ENTER_EXIT_KEY_WINDOW_VISIBLE: usize = 0x01 | 0x20 | 0x200;
    unsafe {
        let area = send!(class(c"NSTrackingArea"), c"alloc" => Id);
        let area = send!(area, c"initWithRect:options:owner:userInfo:" => Id,
            rect(0., 0., 0., 0.) => Rect, ENTER_EXIT_KEY_WINDOW_VISIBLE => usize,
            view => Id, NIL => Id);
        send!(view, c"addTrackingArea:" => (), area => Id);
        send!(area, c"release" => ());
    }
}

struct Look {
    width: f64,
    height: f64,
    on: bool,
    enabled: bool,
    hover: bool,
    pressed: bool,
    focused: bool,
    title: String,
}
impl Look {
    unsafe fn of(button: Id) -> Self {
        unsafe {
            let size = rect_of(button, c"bounds").size;
            let yes = |name: &CStr| send!(button, name => ObjcBool) == flag(true);
            let window = send!(button, c"window" => Id);
            let mut hover = false;
            let mut focused = false;
            if !window.is_null() {
                let at = send!(window, c"mouseLocationOutsideOfEventStream" => Point);
                let at =
                    send!(button, c"convertPoint:fromView:" => Point, at => Point, NIL => Id);
                hover = (0.0..size.width).contains(&at.x) && (0.0..size.height).contains(&at.y);
                focused = send!(window, c"firstResponder" => Id) == button
                    && send!(window, c"isKeyWindow" => ObjcBool) == flag(true);
            }
            let title = send!(button, c"title" => Id);
            let title = send!(title, c"UTF8String" => *const std::ffi::c_char);
            let enabled = yes(c"isEnabled");
            Self {
                width: size.width,
                height: size.height,
                on: send!(button, c"state" => isize) == 1,
                enabled,
                hover: hover && enabled,
                pressed: yes(c"isHighlighted"),
                focused,
                title: if title.is_null() {
                    String::new()
                } else {
                    CStr::from_ptr(title).to_string_lossy().into_owned()
                },
            }
        }
    }
    fn area(&self) -> Rect {
        rect(0., 0., self.width, self.height)
    }
    /// The fill and text color of a selectable shape.
    fn colors(&self) -> (Color, Color) {
        match (self.on, self.enabled) {
            (true, true) => (RED, WHITE),
            (true, false) => (Color::Rgb(0xd3202c, 0.3), QUIET),
            (false, true) if self.hover || self.pressed => (RAISED_HOVER, TEXT),
            (false, true) => (RAISED, TEXT),
            (false, false) => (Color::Rgb(0x1d222b, 0.6), Color::Rgb(0xa3abb5, 0.55)),
        }
    }
    fn focus_ring(&self, radius: f64) {
        if self.focused {
            let color = if self.on { TEXT } else { BRIGHT_RED };
            C.outline(self.area(), radius, 2.0, color);
        }
    }
    fn center_text(&self, color: Color, size: f64, weight: f64) {
        let y = (self.height - size * 1.2) / 2.0 - 0.5;
        C.text_center((self.width / 2.0, y), &self.title, (size, weight), color);
    }
}

extern "C" fn draw_switch(view: Id, _: Sel, _: Rect) {
    let look = unsafe { Look::of(view) };
    let (fill, _) = look.colors();
    let track = rect(0., (look.height - 22.0) / 2.0, 40.0, 22.0);
    let (top, radius) = (track.origin.y, 11.0);
    C.fill(rect(0., top, 40., 22.), radius, fill);
    if !look.on {
        C.outline(rect(0., top, 40., 22.), radius, 1.0, EDGE);
    }
    let x = if look.on { 21.0 } else { 3.0 };
    let knob = match (look.on, look.enabled) {
        (true, true) => WHITE,
        (_, true) => TEXT,
        _ => Color::Rgb(0xa3abb5, 0.6),
    };
    C.fill(rect(x, top + 3.0, 16., 16.), 8.0, knob);
    if look.focused {
        let color = if look.on { TEXT } else { BRIGHT_RED };
        C.outline(track, radius, 2.0, color);
    }
}

extern "C" fn draw_chip(view: Id, _: Sel, _: Rect) {
    let look = unsafe { Look::of(view) };
    let (fill, ink) = look.colors();
    C.fill(look.area(), 6.0, fill);
    let weight = if look.on { SEMIBOLD } else { MEDIUM };
    look.center_text(ink, 12.0, weight);
    look.focus_ring(6.0);
}

extern "C" fn draw_primary(view: Id, _: Sel, _: Rect) {
    let mut look = unsafe { Look::of(view) };
    look.on = true;
    let (fill, ink) = look.colors();
    C.fill(look.area(), 6.0, fill);
    if look.hover || look.pressed {
        let shade = if look.pressed { 0.28 } else { 0.14 };
        C.fill(look.area(), 6.0, Color::Rgb(0x000000, shade));
    }
    look.center_text(ink, 13.0, SEMIBOLD);
    look.focus_ring(6.0);
}

extern "C" fn draw_secondary(view: Id, _: Sel, _: Rect) {
    let mut look = unsafe { Look::of(view) };
    look.on = false;
    let (fill, ink) = look.colors();
    C.fill(look.area(), 6.0, fill);
    C.outline(look.area(), 6.0, 1.0, EDGE);
    look.center_text(ink, 13.0, MEDIUM);
    look.focus_ring(6.0);
}

extern "C" fn draw_nav(view: Id, _: Sel, _: Rect) {
    let look = unsafe { Look::of(view) };
    if look.on {
        C.fill(look.area(), 6.0, RED);
    } else if look.hover {
        C.fill(look.area(), 6.0, Color::Rgb(0xffffff, 0.08));
    }
    let (ink, weight) = if look.on {
        (WHITE, SEMIBOLD)
    } else {
        (TEXT, MEDIUM)
    };
    let y = (look.height - 16.0) / 2.0;
    C.text((12.0, y), &look.title, (13.0, weight), ink);
    look.focus_ring(6.0);
}

extern "C" fn draw_icon_tile(view: Id, _: Sel, _: Rect) {
    unsafe {
        let look = Look::of(view);
        let (fill, ink) = look.colors();
        C.fill(look.area(), 6.0, fill);
        let icon = Icon::decode(send!(view, c"tag" => isize) - 100);
        let image = load_icon(icon, Tint::Adaptive, true);
        if image.is_null() {
            C.text_center((look.width / 2., 10.), "Text", (11., MEDIUM), ink);
        } else {
            let (w, h) = if icon == Icon::Bat {
                (30.0, 20.0)
            } else {
                (20.0, 20.0)
            };
            // Recolor the artwork: draw it, then fill only where it has ink.
            let tinted = send!(class(c"NSImage"), c"alloc" => Id);
            let size = Size {
                width: w,
                height: h,
            };
            let tinted = send!(tinted, c"initWithSize:" => Id, size => Size);
            send!(tinted, c"lockFocus" => ());
            const SOURCE_OVER: usize = 2;
            const SOURCE_ATOP: usize = 5;
            let draw = |image: Id, area: Rect| {
                send!(image, c"drawInRect:fromRect:operation:fraction:respectFlipped:hints:" => (),
                    area => Rect, rect(0., 0., 0., 0.) => Rect, SOURCE_OVER => usize,
                    1.0_f64 => f64, flag(true) => ObjcBool, NIL => Id);
            };
            draw(image, rect(0., 0., w, h));
            send!(C.color(ink, 1.0), c"set" => ());
            let context = send!(class(c"NSGraphicsContext"), c"currentContext" => Id);
            send!(context, c"setCompositingOperation:" => (), SOURCE_ATOP => usize);
            let path = send!(class(c"NSBezierPath"), c"bezierPathWithRect:" => Id,
                rect(0., 0., w, h) => Rect);
            send!(path, c"fill" => ());
            send!(tinted, c"unlockFocus" => ());
            draw(
                tinted,
                rect((look.width - w) / 2., (look.height - h) / 2., w, h),
            );
            send!(tinted, c"release" => ());
            send!(image, c"release" => ());
        }
        look.focus_ring(6.0);
    }
}

fn draw_check((x, y): (f64, f64), ink: Color) {
    let points = [
        (0., 5.4),
        (1.6, 3.8),
        (4.5, 6.6),
        (10.4, 0.),
        (12., 1.6),
        (4.6, 10.),
    ];
    C.polygon(&points.map(|(dx, dy)| (x + dx, y + dy)), ink);
}

/// One app in the list; checked means outside Arkies.
extern "C" fn draw_app_tile(view: Id, _: Sel, _: Rect) {
    const ICON: f64 = 22.0;
    const LONGEST: usize = 24;
    let look = unsafe { Look::of(view) };
    let fill = if look.hover { RAISED_HOVER } else { RAISED };
    C.fill(look.area(), 8.0, fill);
    if look.on {
        C.outline(look.area(), 8.0, 1.5, if look.enabled { BRIGHT_RED } else { EDGE });
        let ink = if look.enabled { BRIGHT_RED } else { QUIET };
        draw_check((look.width - 26.0, (look.height - 10.0) / 2.0), ink);
    }
    unsafe {
        let icon = apps::app_icon(send!(view, c"tag" => isize));
        if !icon.is_null() {
            const SOURCE_OVER: usize = 2;
            let area = rect(12., (look.height - ICON) / 2., ICON, ICON);
            send!(icon, c"drawInRect:fromRect:operation:fraction:respectFlipped:hints:" => (),
                area => Rect, rect(0., 0., 0., 0.) => Rect, SOURCE_OVER => usize,
                1.0_f64 => f64, flag(true) => ObjcBool, NIL => Id);
        }
    }
    let mut name = look.title.clone();
    if name.chars().count() > LONGEST {
        name = name.chars().take(LONGEST - 1).collect::<String>() + "\u{2026}";
    }
    let ink = if look.enabled { TEXT } else { QUIET };
    C.text((44., (look.height - 16.) / 2.), &name, (13., MEDIUM), ink);
    look.focus_ring(8.0);
}

/// A module choice that also shows its live value.
extern "C" fn draw_stat_tile(view: Id, _: Sel, _: Rect) {
    let look = unsafe { Look::of(view) };
    let tag = unsafe { send!(view, c"tag" => isize) };
    let Some(module) = Module::decode(tag - system_panel::MODULE_TAG) else {
        return;
    };
    let fill = if look.hover { RAISED_HOVER } else { RAISED };
    C.fill(look.area(), 8.0, fill);
    if look.on && look.enabled {
        C.outline(look.area(), 8.0, 1.5, BRIGHT_RED);
    }
    let (strong, quiet) = if look.enabled {
        (TEXT, QUIET)
    } else {
        (Color::Rgb(0xa3abb5, 0.6), Color::Rgb(0xa3abb5, 0.6))
    };
    system_panel::with(|p| {
        let mark = if look.enabled {
            stats_items::color_of(module, p)
        } else {
            EDGE
        };
        C.fill(rect(14., 17., 8., 8.), 2., mark);
        C.text((28., 13.), module.name(), (12., SEMIBOLD), quiet);
        // The check shows the choice without relying on the red edge.
        if look.on {
            let ink = if look.enabled { BRIGHT_RED } else { quiet };
            draw_check((look.width - 25.0, 14.6), ink);
        }
        if !p.shown.stats_on {
            C.text((14., 35.), "–", (20., SEMIBOLD), strong);
        } else if module == Module::Network {
            for (y, arrow, value, color) in [
                (33., "↓", p.snapshot.net_down, Color::Blue),
                (48., "↑", p.snapshot.net_up, Color::Orange),
            ] {
                C.text((14., y), arrow, (12., SEMIBOLD), color);
                let rate = stats_items::rate_text(value);
                C.text((28., y), &rate, (12., SEMIBOLD), strong);
            }
        } else {
            let value = match module {
                Module::Battery if p.snapshot.battery.is_none() => "None".into(),
                _ => stats_items::percent_text(stats_items::share(module, p)),
            };
            C.text((14., 35.), &value, (20., SEMIBOLD), strong);
        }
    });
    look.focus_ring(8.0);
}

/// Today's work numbers, as cards and a list of apps.
extern "C" fn draw_work(view: Id, _: Sel, _: Rect) {
    use arkies::worktime::duration;
    const GAP: f64 = 10.0;
    const CARD: f64 = 88.0;
    const ROW: f64 = 32.0;
    let width = unsafe { rect_of(view, c"bounds").size.width };
    work_panel::with(|w| {
        let t = &w.today;
        if w.off || w.missing || t.first.is_none() {
            let message = if w.off {
                "Work Time is off. Turn it on to read today\u{2019}s numbers."
            } else if w.missing {
                "Hysn Internal has not written any activity yet."
            } else {
                "No activity from Hysn Internal yet today."
            };
            C.fill(rect(0., 0., width, CARD), 8., RAISED);
            C.text_center((width / 2., CARD / 2. - 9.), message, (13., MEDIUM), QUIET);
            return;
        }
        let since = t.first.map(|f| format!("Since {}", work_panel::clock(f, w.offset)));
        let percent = |share: Option<f64>| share.map_or("\u{2013}".into(), |s| format!("{:.0}%", s * 100.));
        let cards = [
            ("Work time", duration(t.work_seconds), since.unwrap_or_default(), None),
            (
                "Activity score",
                t.score.map_or("\u{2013}".into(), |s| format!("{s:.0}")),
                "Average, out of 100".into(),
                t.score.map(|s| s / 100.),
            ),
            (
                "Active share",
                percent(t.active_share),
                "Arkies\u{2019}s estimate".into(),
                t.active_share,
            ),
            ("Breaks", duration(t.break_seconds), "Idle or screen locked".into(), None),
        ];
        let each = (width - GAP * 3.) / 4.;
        for (i, (title, value, detail, level)) in cards.into_iter().enumerate() {
            let x = i as f64 * (each + GAP);
            C.fill(rect(x, 0., each, CARD), 8., RAISED);
            C.text((x + 14., 12.), title, (12., SEMIBOLD), QUIET);
            C.text((x + 14., 32.), &value, (20., SEMIBOLD), TEXT);
            C.text((x + 14., 62.), &detail, (11., REGULAR), QUIET);
            if let Some(level) = level {
                let track = rect(x + 14., CARD - 8., each - 28., 3.);
                C.fill(track, 1.5, EDGE);
                let filled = (each - 28.) * level.clamp(0., 1.);
                C.fill(rect(x + 14., CARD - 8., filled, 3.), 1.5, BRIGHT_RED);
            }
        }
        let top = CARD + 26.;
        C.text((0., top), "Most used apps today", (13., SEMIBOLD), TEXT);
        let longest = t.apps.first().map_or(1, |(_, s)| (*s).max(1)) as f64;
        for (i, (name, seconds)) in t.apps.iter().enumerate() {
            let y = top + 28. + i as f64 * ROW;
            C.text((0., y), name, (13., MEDIUM), TEXT);
            C.text_right((width, y), &duration(*seconds), (13., MEDIUM), QUIET);
            C.fill(rect(0., y + 21., width, 4.), 2., RAISED);
            let filled = width * (*seconds as f64 / longest);
            C.fill(rect(0., y + 21., filled.max(4.), 4.), 2., RED);
        }
        if t.apps.is_empty() {
            C.text((0., top + 28.), "No app names recorded today.", (12., REGULAR), QUIET);
        }
    });
}

/// The night scene behind the window: sidebar, searchlight and skyline.
extern "C" fn draw_backdrop(view: Id, _: Sel, _: Rect) {
    let size = unsafe { rect_of(view, c"bounds").size };
    C.fill(rect(0., 0., size.width, size.height), 0., NIGHT);
    unsafe {
        let gradient = send!(class(c"NSGradient"), c"alloc" => Id);
        let gradient = send!(gradient, c"initWithStartingColor:endingColor:" => Id,
            C.color(Color::Rgb(0x07090c, 1.0), 1.0) => Id,
            C.color(Color::Rgb(0x25303f, 1.0), 1.0) => Id);
        send!(gradient, c"drawInRect:angle:" => (),
            rect(0., 0., SIDEBAR, HEIGHT) => Rect, 90.0_f64 => f64);
        send!(gradient, c"release" => ());
    }
    // The beam leaves a rooftop and meets both sides of the disc.
    let (disc, radius) = ((95.0, 92.0), 40.0);
    let lamp = (148.0, 448.0);
    C.polygon(
        &[
            (lamp.0 - 3., lamp.1),
            (disc.0 - radius, disc.1 + 6.),
            (disc.0 + radius, disc.1 - 2.),
            (lamp.0 + 3., lamp.1),
        ],
        Color::Rgb(0xff4650, 0.13),
    );
    let circle = |r: f64, color| C.fill(rect(disc.0 - r, disc.1 - r, r * 2., r * 2.), r, color);
    circle(radius, Color::Rgb(0xe02a36, 1.0));
    C.bat((disc.0, disc.1), 62.0, BLACK);

    let far = Color::Rgb(0x161c26, 1.0);
    for (x, width, height) in [
        (0., 26., 96.),
        (30., 22., 124.),
        (58., 30., 88.),
        (92., 20., 112.),
        (116., 26., 80.),
        (168., 22., 104.),
    ] {
        C.fill(rect(x, HEIGHT - height, width, height), 0., far);
    }
    let near = Color::Rgb(0x06080b, 1.0);
    for (x, width, height) in [
        (0., 18., 58.),
        (18., 28., 78.),
        (46., 22., 44.),
        (68., 34., 66.),
        (102., 26., 50.),
        (128., 40., 88.),
        (168., 22., 60.),
    ] {
        C.fill(rect(x, HEIGHT - height, width, height), 0., near);
    }
    // Stepped crowns and spires.
    for (x, base, half, top) in [(32., 78., 8., 112.), (85., 66., 10., 92.)] {
        let y = HEIGHT - base;
        C.polygon(&[(x - half, y), (x, HEIGHT - top), (x + half, y)], near);
    }
    C.fill(rect(140., HEIGHT - 93., 16., 6.), 0., near);
    for (x, y) in [
        (24., 64.),
        (36., 50.),
        (36., 34.),
        (75., 54.),
        (90., 40.),
        (75., 26.),
        (110., 36.),
        (134., 74.),
        (146., 60.),
        (158., 60.),
        (134., 46.),
        (158., 30.),
        (176., 46.),
        (6., 40.),
    ] {
        C.fill(rect(x, HEIGHT - y, 3., 4.), 0., Color::Rgb(0xff4650, 0.8));
    }
}

/// Gives a view the solid window color, so text on it is always readable.
pub unsafe fn fill_background(view: Id) {
    unsafe {
        send!(view, c"setWantsLayer:" => (), flag(true) => ObjcBool);
        let layer = send!(view, c"layer" => Id);
        let color = send!(C.color(NIGHT, 1.0), c"CGColor" => Id);
        send!(layer, c"setBackgroundColor:" => (), color => Id);
    }
}
pub unsafe fn text_color(color: Color) -> Id {
    unsafe { C.color(color, 1.0) }
}

/// A condensed face that comes with macOS gives titles their poster feel.
pub unsafe fn title_font(size: f64) -> Id {
    unsafe {
        let name = CString::new("AvenirNextCondensed-Bold").unwrap_or_default();
        let font = send!(class(c"NSFont"), c"fontWithName:size:" => Id,
            text(&name) => Id, size => f64);
        if font.is_null() {
            send!(class(c"NSFont"), c"boldSystemFontOfSize:" => Id, size => f64)
        } else {
            font
        }
    }
}
pub unsafe fn body_font(size: f64, strong: bool) -> Id {
    let weight = if strong { SEMIBOLD } else { REGULAR };
    unsafe {
        send!(class(c"NSFont"), c"monospacedDigitSystemFontOfSize:weight:" => Id,
            size => f64, weight => f64)
    }
}
