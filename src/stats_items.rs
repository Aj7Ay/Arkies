//! One compact menu bar item for all stats, with a detail panel per module.
#![deny(unsafe_op_in_unsafe_fn)]
use super::{
    class,
    draw::{rect, Canvas, Color, BOLD, MEDIUM, REGULAR, SEMIBOLD},
    flag, new_status_item, objc_allocateClassPair, objc_msgSend, objc_registerClassPair,
    pop_menu, remove_status_item, selector, system_panel,
    system_panel::Panel,
    text, wants_menu, Id, ObjcBool, Point, Rect, Sel, Size, Ui, NIL,
};
use arkies::system::{
    format_memory, format_rate, format_storage, format_time, low_battery, percent, History, Module, Power,
};
use std::{
    cell::Cell,
    ffi::{c_void, CString},
    time::{Duration, Instant},
};

const PANEL_WIDTH: f64 = 280.0;
const EDGE: f64 = 16.0;
const INNER: f64 = PANEL_WIDTH - 2.0 * EDGE;
const ITEM_HEIGHT: f64 = 22.0;
const SEGMENT_GAP: f64 = 8.0;
const STATS_NAME: &std::ffi::CStr = c"Arkies.Stats.v6";
const TOP_PROCESSES: usize = 5;

#[derive(Clone, Copy)]
struct Popover {
    popover: Id,
    view: Id,
}
thread_local! {
    static ITEM: Cell<Option<(Id, Id)>> = const { Cell::new(None) };
    static POPOVER: Cell<Option<Popover>> = const { Cell::new(None) };
    static OPEN: Cell<Option<Module>> = const { Cell::new(None) };
    static CLOSED: Cell<Option<(Module, Instant)>> = const { Cell::new(None) };
}

pub(super) fn open_module() -> Option<Module> {
    OPEN.get()
}

// ---------------------------------------------------------------- menu bar

pub(super) fn share(module: Module, p: &Panel) -> Option<f64> {
    let s = &p.snapshot;
    match module {
        Module::Cpu => s.cpu.map(|c| c.busy()),
        Module::Gpu => s.gpu.map(f64::from),
        Module::Ram => s
            .ram
            .and_then(|r| percent(r.used(), r.total))
            .map(f64::from),
        Module::Disk => s
            .disk
            .and_then(|(free, total)| percent(total - free, total))
            .map(f64::from),
        Module::Battery => s.battery.map(|b| f64::from(b.percent)),
        Module::Network => None,
    }
}
pub(super) fn percent_text(value: Option<f64>) -> String {
    value.map_or_else(|| "–".into(), |v| format!("{v:.0}%"))
}
pub(super) fn rate_text(value: Option<f64>) -> String {
    value.map_or_else(|| "–".into(), format_rate)
}

pub(super) fn color_of(module: Module, p: &Panel) -> Color {
    match module {
        Module::Cpu | Module::Network => Color::Blue,
        Module::Gpu => Color::Aqua,
        Module::Ram => Color::Violet,
        Module::Disk => Color::Yellow,
        Module::Battery if low_battery(p.snapshot.battery) => Color::Red,
        Module::Battery => Color::Green,
    }
}

fn segment_width(module: Module, p: &Panel) -> f64 {
    if module == Module::Network {
        return 50.0;
    }
    let graph = match (p.shown.graphs, module) {
        (false, _) => 0.0,
        (true, Module::Disk | Module::Battery) => 8.0,
        (true, _) => 28.0,
    };
    // Grow only for "100%", so that shorter values leave no wide gap.
    let full = share(module, p).is_some_and(|v| v >= 99.5);
    graph + if full { 32.0 } else { 25.0 }
}

/// Selected modules with the left edge and width of each.
fn segments(p: &Panel) -> Vec<(Module, f64, f64)> {
    let mut x = 0.0;
    Module::ALL
        .into_iter()
        .filter(|m| p.modules() & m.bit() != 0)
        .map(|m| {
            let segment = (m, x, segment_width(m, p));
            x += segment.2 + SEGMENT_GAP;
            segment
        })
        .collect()
}
fn strip_width(p: &Panel) -> f64 {
    segments(p).last().map_or(0.0, |(_, x, w)| x + w)
}

fn draw_strip(c: Canvas, p: &Panel) {
    for (module, x, _) in segments(p) {
        draw_segment(c, module, p, x);
    }
}

fn draw_segment(c: Canvas, module: Module, p: &Panel, mut x: f64) {
    let ink = Color::Ink(1.0);
    if module == Module::Network {
        for (y, arrow, value, color) in [
            (0.0, "↑", p.snapshot.net_up, Color::Orange),
            (10.5, "↓", p.snapshot.net_down, Color::Blue),
        ] {
            c.text((x, y), arrow, (9.0, BOLD), color);
            c.text((x + 9.0, y), &rate_text(value), (9.0, MEDIUM), ink);
        }
        return;
    }
    let value = share(module, p);
    let color = color_of(module, p);
    if p.shown.graphs {
        let history = match module {
            Module::Cpu => Some(&p.cpu_history),
            Module::Gpu => Some(&p.gpu_history),
            Module::Ram => Some(&p.ram_history),
            _ => None,
        };
        if let Some(history) = history {
            c.fill(rect(x, 3.0, 25.0, 16.0), 3.0, Color::Ink(0.15));
            let bars = history.last(21);
            let start = x + 23.0 - bars.len() as f64;
            for (i, v) in bars.enumerate() {
                let h = ((v / 100.0).clamp(0.0, 1.0) * 12.0).max(1.0);
                c.fill(rect(start + i as f64, 17.0 - h, 1.0, h), 0.0, color);
            }
            x += 28.0;
        } else {
            c.fill(rect(x, 3.0, 5.0, 16.0), 2.0, Color::Ink(0.2));
            let h = value.unwrap_or(0.0) / 100.0 * 16.0;
            c.fill(rect(x, 19.0 - h, 5.0, h), 2.0, color);
            x += 8.0;
        }
    }
    let label = if module == Module::Battery {
        "BAT".into()
    } else {
        module.name().to_uppercase()
    };
    c.text((x, 1.0), &label, (7.5, SEMIBOLD), Color::Ink(0.75));
    c.text((x, 8.0), &percent_text(value), (11.0, MEDIUM), ink);
}

/// Does this view sit on a dark background? The menu bar follows the wallpaper.
pub(super) unsafe fn is_dark(view: Id) -> bool {
    unsafe {
        if send!(view, c"respondsToSelector:" => ObjcBool, selector(c"effectiveAppearance") => Sel)
            != flag(true)
        {
            return false;
        }
        let look = send!(view, c"effectiveAppearance" => Id);
        let name = send!(look, c"name" => Id);
        !name.is_null()
            && send!(name, c"containsString:" => ObjcBool, text(c"Dark") => Id) == flag(true)
    }
}

pub(super) unsafe fn picture(size: Size, draw: impl FnOnce()) -> Id {
    unsafe {
        let image = send!(class(c"NSImage"), c"alloc" => Id);
        let image = send!(image, c"initWithSize:" => Id, size => Size);
        send!(image, c"lockFocusFlipped:" => (), flag(true) => ObjcBool);
        draw();
        send!(image, c"unlockFocus" => ());
        image
    }
}

fn spoken(module: Module, p: &Panel) -> String {
    if module == Module::Network {
        format!(
            "Network: {} down, {} up",
            rate_text(p.snapshot.net_down),
            rate_text(p.snapshot.net_up)
        )
    } else {
        format!("{}: {}", module.name(), percent_text(share(module, p)))
    }
}

/// Adds or removes the item to match the selected modules.
pub(super) unsafe fn sync(ui: Ui) {
    let Some((modules, inside)) = system_panel::with(|p| (p.modules(), p.shown.inside)) else {
        return;
    };
    if open_module().is_some_and(|m| modules & m.bit() == 0) {
        close();
    }
    unsafe {
        if modules == 0 {
            remove(ui);
        } else if ITEM.get().is_none() {
            // Left of the divider is inside Arkies; place 0 is at the far right.
            let place = if inside { super::inside_place() } else { 0.0 };
            if let Some((item, button)) = new_status_item(ui.bar, STATS_NAME, place) {
                send!(button, c"setTarget:" => (), ui.target => Id);
                send!(button, c"setAction:" => (), selector(c"statsClick:") => Sel);
                super::send_on_both_clicks(button);
                ITEM.set(Some((item, button)));
            }
        }
    }
    refresh();
}

unsafe fn remove(ui: Ui) {
    if let Some((item, _)) = ITEM.take() {
        unsafe { remove_status_item(ui.bar, item) };
    }
}

/// Puts the item back on its chosen side of the divider.
pub(super) unsafe fn place_again(ui: Ui) {
    close();
    unsafe {
        remove(ui);
        sync(ui);
    }
}

pub(super) fn refresh() {
    if let Some((item, button)) = ITEM.get() {
        unsafe {
            // Colors need a real image, so pick the text color ourselves.
            let dark = is_dark(button);
            let Some((image, width, label)) = system_panel::with(|p| {
                let width = strip_width(p);
                let size = Size {
                    width,
                    height: ITEM_HEIGHT,
                };
                let image = picture(size, || draw_strip(Canvas { dark, live: true }, p));
                let labels: Vec<_> = segments(p).iter().map(|s| spoken(s.0, p)).collect();
                (image, width, labels.join(", "))
            }) else {
                return;
            };
            send!(button, c"setImage:" => (), image => Id);
            send!(image, c"release" => ());
            send!(item, c"setLength:" => (), width => f64);
            if let Ok(label) = CString::new(label) {
                send!(button, c"setToolTip:" => (), text(&label) => Id);
                send!(button, c"setAccessibilityLabel:" => (), text(&label) => Id);
            }
        }
    }
    if let (Some(module), Some(p)) = (OPEN.get(), POPOVER.get()) {
        unsafe {
            send!(p.view, c"setNeedsDisplay:" => (), flag(true) => ObjcBool);
            if let Some(Ok(label)) = system_panel::with(|p| CString::new(spoken(module, p))) {
                send!(p.view, c"setAccessibilityLabel:" => (), text(&label) => Id);
            }
        }
    }
}

// ------------------------------------------------------------- detail panel

struct Page {
    c: Canvas,
    y: f64,
}
impl Page {
    fn row(&mut self, mark: Option<Color>, label: &str, value: &str) {
        let mut x = EDGE;
        if let Some(color) = mark {
            self.c.fill(rect(x, self.y + 5.0, 8.0, 8.0), 2.0, color);
            x += 14.0;
        }
        self.c
            .text((x, self.y), label, (12.0, REGULAR), Color::Ink(0.6));
        self.c.text_right(
            (PANEL_WIDTH - EDGE, self.y),
            value,
            (12.0, MEDIUM),
            Color::Ink(0.88),
        );
        self.y += 20.0;
    }
    fn title(&mut self, title: &str) {
        self.y += 8.0;
        self.c.fill(
            rect(EDGE, self.y, INNER, 1.0),
            0.0,
            Color::Ink(0.1),
        );
        self.y += 8.0;
        self.c.text(
            (EDGE, self.y),
            title,
            (11.0, SEMIBOLD),
            Color::Ink(0.6),
        );
        self.y += 18.0;
    }
    fn chart(&mut self, lines: &[(&History, Color)], top: f64) {
        self.c
            .fill(rect(EDGE, self.y, INNER, 64.0), 6.0, Color::Ink(0.05));
        for (history, color) in lines {
            self.c.trend(
                rect(EDGE + 4.0, self.y + 6.0, INNER - 8.0, 54.0),
                history,
                top,
                *color,
            );
        }
        self.y += 74.0;
    }
    /// Parts of a whole, left to right with a small gap between them.
    fn meter(&mut self, parts: &[(f64, Color)]) {
        self.c
            .fill(rect(EDGE, self.y, INNER, 8.0), 3.0, Color::Ink(0.1));
        let mut x = EDGE;
        for (part, color) in parts {
            let width = part.clamp(0.0, 1.0) * INNER;
            self.c
                .fill(rect(x, self.y, (width - 2.0).max(1.0), 8.0), 3.0, *color);
            x += width;
        }
        self.y += 18.0;
    }
    fn processes(&mut self, p: &Panel, memory: bool) {
        self.title("Top processes");
        let rows = if memory { &p.top_memory } else { &p.top_cpu };
        let end = self.y + TOP_PROCESSES as f64 * 20.0;
        if rows.is_empty() {
            self.row(None, "Reading…", "");
        }
        for (name, value) in rows.iter().take(TOP_PROCESSES) {
            let mut short: String = name.chars().take(26).collect();
            if short.len() < name.len() {
                short.push('…');
            }
            self.row(None, &short, value);
        }
        self.y = end; // Keep the panel still while the list changes.
    }
}

fn draw_panel(c: Canvas, module: Module, p: &Panel) -> f64 {
    let color = color_of(module, p);
    let s = &p.snapshot;
    let none = || "Unavailable".to_owned();
    let mut page = Page { c, y: 46.0 };
    c.text(
        (EDGE, 15.0),
        module.name(),
        (14.0, SEMIBOLD),
        Color::Ink(0.88),
    );
    if module != Module::Network {
        c.text_right(
            (PANEL_WIDTH - EDGE, 9.0),
            &percent_text(share(module, p)),
            (22.0, SEMIBOLD),
            Color::Ink(0.88),
        );
    }
    match module {
        Module::Cpu => {
            page.chart(&[(&p.cpu_history, color)], 100.0);
            let part = |f: fn(arkies::system::CpuLoad) -> f64| percent_text(s.cpu.map(f));
            page.row(None, "User", &part(|c| c.user));
            page.row(None, "System", &part(|c| c.system));
            page.row(None, "Idle", &part(|c| c.idle));
            let load = s
                .load
                .map_or_else(none, |[a, b, c]| format!("{a:.2}  {b:.2}  {c:.2}"));
            page.row(None, "Load average", &load);
            page.row(None, "Uptime", &s.uptime.map_or_else(none, format_time));
            page.title("Cores");
            let slot = INNER / s.cores.len().max(1) as f64;
            for (i, busy) in s.cores.iter().enumerate() {
                let x = EDGE + i as f64 * slot;
                let h = (busy / 100.0).clamp(0.0, 1.0) * 28.0;
                let width = (slot - 2.0).min(20.0);
                c.fill(rect(x, page.y, width, 28.0), 2.0, Color::Ink(0.08));
                c.fill(rect(x, page.y + 28.0 - h, width, h), 2.0, color);
            }
            page.y += 32.0;
            page.processes(p, false);
        }
        Module::Gpu => page.chart(&[(&p.gpu_history, color)], 100.0),
        Module::Ram => {
            page.chart(&[(&p.ram_history, color)], 100.0);
            let parts = s.ram.map(|r| {
                [
                    ("App memory", r.app, Color::Blue),
                    ("Wired", r.wired, Color::Orange),
                    ("Compressed", r.compressed, Color::Aqua),
                ]
            });
            if let (Some(parts), Some(r)) = (parts, s.ram) {
                page.meter(&parts.map(|(_, n, color)| (n as f64 / r.total as f64, color)));
                for (name, bytes, color) in parts {
                    page.row(Some(color), name, &format_memory(bytes));
                }
                let used = format!("{} of {}", format_memory(r.used()), format_memory(r.total));
                page.row(None, "Used", &used);
            }
            page.row(None, "Pressure", s.pressure.unwrap_or("Unavailable"));
            page.row(None, "Swap used", &s.swap.map_or_else(none, format_memory));
            page.processes(p, true);
        }
        Module::Disk => {
            if let Some((free, total)) = s.disk {
                let used = total - free;
                page.meter(&[(used as f64 / total as f64, color)]);
                page.row(None, "Used", &format_storage(used));
                page.row(None, "Free", &format_storage(free));
                page.row(None, "Total", &format_storage(total));
            }
            page.title("Activity");
            let top = p.read_history.peak().max(p.write_history.peak());
            page.chart(
                &[
                    (&p.read_history, Color::Blue),
                    (&p.write_history, Color::Orange),
                ],
                top.max(1e6),
            );
            page.row(Some(Color::Blue), "Read", &rate_text(s.disk_read));
            page.row(Some(Color::Orange), "Write", &rate_text(s.disk_write));
            page.row(None, "Chart peak", &format_rate(top));
        }
        Module::Network => {
            let top = p.down_history.peak().max(p.up_history.peak());
            page.chart(
                &[
                    (&p.down_history, Color::Blue),
                    (&p.up_history, Color::Orange),
                ],
                top.max(10_000.0),
            );
            page.row(Some(Color::Blue), "Download", &rate_text(s.net_down));
            page.row(Some(Color::Orange), "Upload", &rate_text(s.net_up));
            page.row(None, "Chart peak", &format_rate(top));
            page.title("Since Arkies opened");
            page.row(None, "Received", &format_storage(p.net_total.0));
            page.row(None, "Sent", &format_storage(p.net_total.1));
            page.title("Connection");
            let (interface, ip) = p
                .network
                .address
                .clone()
                .unwrap_or_else(|| ("Not connected".into(), "–".into()));
            page.row(None, "Interface", &interface);
            page.row(None, "Local IP", &ip);
        }
        Module::Battery => {
            if let Some(b) = s.battery {
                page.meter(&[(f64::from(b.percent) / 100.0, color)]);
                let source = match b.power {
                    Power::Ac => "Power adapter",
                    Power::Battery => "Battery",
                    Power::Unknown => "Unknown",
                };
                page.row(None, "Power source", source);
                page.row(None, "Charging", if b.charging { "Yes" } else { "No" });
                let (label, time) = match (b.power, b.charging) {
                    (Power::Battery, _) => ("Time left", b.minutes),
                    (_, true) => ("Time to full", b.minutes),
                    _ => ("Time left", None),
                };
                let time = match (time, b.power, b.charging) {
                    (Some(m), ..) => format!("{} h {:02} min", m / 60, m % 60),
                    (None, Power::Ac, false) => "Plugged in".into(),
                    _ => "Estimating…".into(),
                };
                page.row(None, label, &time);
                let cycles = s.cycles.map_or_else(none, |n| n.to_string());
                page.row(None, "Charge cycles", &cycles);
            } else {
                page.row(None, "No internal battery", "");
            }
        }
    }
    page.y + 10.0
}

fn panel_height(module: Module) -> f64 {
    let measure = Canvas {
        dark: false,
        live: false,
    };
    system_panel::with(|p| draw_panel(measure, module, p)).unwrap_or(100.0)
}

extern "C" fn draw_rect(view: Id, _: Sel, _: Rect) {
    let Some(module) = OPEN.get() else { return };
    // SAFETY: AppKit calls this on the main thread with a drawing context.
    unsafe {
        let dark = is_dark(view);
        system_panel::with(|p| draw_panel(Canvas { dark, live: true }, module, p));
    }
}
extern "C" fn is_flipped(_: Id, _: Sel) -> ObjcBool {
    flag(true)
}

pub(super) unsafe fn install(target: Id) -> Result<(), &'static str> {
    unsafe {
        let kind = objc_allocateClassPair(class(c"NSView"), c"ArkiesStatsView".as_ptr(), 0);
        #[cfg(target_arch = "aarch64")]
        let flipped_types = c"B@:";
        #[cfg(target_arch = "x86_64")]
        let flipped_types = c"c@:";
        if kind.is_null()
            || super::class_addMethod(
                kind,
                selector(c"drawRect:"),
                draw_rect as *const c_void,
                c"v@:{CGRect={CGPoint=dd}{CGSize=dd}}".as_ptr(),
            ) == flag(false)
            || super::class_addMethod(
                kind,
                selector(c"isFlipped"),
                is_flipped as *const c_void,
                flipped_types.as_ptr(),
            ) == flag(false)
        {
            return Err("could not create the stats panel");
        }
        objc_registerClassPair(kind);
        let view = send!(kind, c"alloc" => Id);
        let view = send!(view, c"initWithFrame:" => Id, rect(0., 0., PANEL_WIDTH, 100.) => Rect);
        send!(view, c"setAccessibilityElement:" => (), flag(true) => ObjcBool);
        send!(view, c"setAccessibilityRole:" => (), text(c"AXStaticText") => Id);
        let controller = send!(class(c"NSViewController"), c"new" => Id);
        send!(controller, c"setView:" => (), view => Id);
        // The popover lives until Arkies quits.
        let popover = send!(class(c"NSPopover"), c"new" => Id);
        send!(popover, c"setContentViewController:" => (), controller => Id);
        send!(controller, c"release" => ());
        send!(popover, c"setBehavior:" => (), 1_isize => isize); // Transient.
        send!(popover, c"setAnimates:" => (), flag(false) => ObjcBool);
        super::theme::make_dark(popover);
        send!(popover, c"setDelegate:" => (), target => Id);
        POPOVER.set(Some(Popover { popover, view }));
        Ok(())
    }
}

pub(super) fn close() {
    if let (Some(_), Some(p)) = (OPEN.get(), POPOVER.get()) {
        unsafe { send!(p.popover, c"performClose:" => (), NIL => Id) };
    }
}

pub(super) extern "C" fn did_close(_: Id, _: Sel, _: Id) {
    if let Some(module) = OPEN.take() {
        CLOSED.set(Some((module, Instant::now())));
    }
}

/// A click in a gap goes to the nearest module on its left.
fn segment_at(all: &[(Module, f64, f64)], x: f64) -> Option<(Module, f64, f64)> {
    all.iter()
        .rev()
        .find(|s| s.1 <= x)
        .or(all.first())
        .copied()
}

pub(super) extern "C" fn click(_: Id, _: Sel, button: Id) {
    unsafe {
        if wants_menu() {
            close();
            if let Some((item, _)) = ITEM.get() {
                pop_menu(item, button);
            }
            return;
        }
        // Find the clicked module. The image is centered in the button.
        let bounds = super::rect_of(button, c"bounds");
        let app = send!(class(c"NSApplication"), c"sharedApplication" => Id);
        let event = send!(app, c"currentEvent" => Id);
        if event.is_null() {
            return;
        }
        let at = send!(event, c"locationInWindow" => Point);
        let at = send!(button, c"convertPoint:fromView:" => Point, at => Point, NIL => Id);
        let Some(Some((module, x, width))) = system_panel::with(|p| {
            let left = (bounds.size.width - strip_width(p)) / 2.0;
            segment_at(&segments(p), at.x - left).map(|(m, x, w)| (m, x + left, w))
        }) else {
            return;
        };
        // Mouse-down on the item already closed its own panel; leave it closed.
        let just_closed = CLOSED
            .take()
            .is_some_and(|(m, at)| m == module && at.elapsed() < Duration::from_millis(400));
        if just_closed || OPEN.get() == Some(module) {
            close();
            return;
        }
        close();
        let Some(p) = POPOVER.get() else { return };
        OPEN.set(Some(module));
        system_panel::sample_processes();
        let size = Size {
            width: PANEL_WIDTH,
            height: panel_height(module),
        };
        send!(p.popover, c"setContentSize:" => (), size => Size);
        // Point at the clicked module; edge 1 is the lower side.
        send!(p.popover, c"showRelativeToRect:ofView:preferredEdge:" => (),
            rect(x, 0., width, bounds.size.height) => Rect, button => Id, 1_usize => usize);
        refresh();
    }
}

/// Writes every item and panel as an image, for checking the drawing code.
pub(super) unsafe fn snapshot(folder: &str) {
    OPEN.set(Some(Module::Cpu)); // Include the process lists.
    system_panel::sample_processes();
    std::thread::sleep(Duration::from_millis(500));
    system_panel::sample_processes();
    unsafe {
        let save = |name: &str, size: Size, draw: &dyn Fn()| {
            let image = picture(size, draw);
            let data = send!(image, c"TIFFRepresentation" => Id);
            if let Ok(path) = CString::new(format!("{folder}/{name}.tiff")) {
                let _ = send!(data, c"writeToFile:atomically:" => ObjcBool,
                    text(&path) => Id, flag(true) => ObjcBool);
            }
            send!(image, c"release" => ());
        };
        for module in Module::ALL {
            for dark in [false, true] {
                let c = Canvas { dark, live: true };
                let page = |w: f64, h: f64| {
                    let white = if dark { 0.15 } else { 0.97 };
                    let color = send!(class(c"NSColor"), c"colorWithWhite:alpha:" => Id,
                        white => f64, 1.0_f64 => f64);
                    send!(color, c"setFill" => ());
                    let path = send!(class(c"NSBezierPath"), c"bezierPathWithRect:" => Id,
                        rect(0., 0., w, h) => Rect);
                    send!(path, c"fill" => ());
                };
                let look = if dark { "dark" } else { "light" };
                let (width, height) = (PANEL_WIDTH, panel_height(module));
                save(
                    &format!("panel-{}-{look}", module.name()),
                    Size { width, height },
                    &|| {
                        page(width, height);
                        system_panel::with(|p| draw_panel(c, module, p));
                    },
                );
                let width = system_panel::with(strip_width).unwrap_or(30.);
                let height = ITEM_HEIGHT;
                save(&format!("strip-{look}"), Size { width, height }, &|| {
                    page(width, height);
                    system_panel::with(|p| draw_strip(c, p));
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_select_the_module_under_the_pointer() {
        let all = [(Module::Cpu, 0.0, 50.0), (Module::Ram, 58.0, 50.0)];
        let at = |x| segment_at(&all, x).map(|s| s.0);
        assert_eq!(at(-3.0), Some(Module::Cpu));
        assert_eq!(at(20.0), Some(Module::Cpu));
        assert_eq!(at(54.0), Some(Module::Cpu));
        assert_eq!(at(60.0), Some(Module::Ram));
        assert_eq!(at(500.0), Some(Module::Ram));
        assert_eq!(segment_at(&[], 1.0), None);
    }
}
