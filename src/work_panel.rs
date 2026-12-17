//! The Work Time page: today's totals from Hysn Internal, read from its files on
//! this Mac. Nothing is sent anywhere and no sign-in is used. Main thread only.
#![deny(unsafe_op_in_unsafe_fn)]
use super::{
    class,
    draw::{Canvas, Color, MEDIUM, SEMIBOLD},
    flag, new_status_item, objc_msgSend, pop_menu, preference, remove_status_item,
    save_preference, selector, stats_items, text, wants_menu, Id, ObjcBool, Sel, Size, Ui,
};
use arkies::worktime::{date_of, today, Today};
use std::{
    cell::{Cell, RefCell},
    ffi::{CStr, CString},
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Default, Clone)]
pub struct Shown {
    pub today: Today,
    /// Seconds to add to a time to get the local clock.
    pub offset: i64,
    pub updated: Option<i64>,
    pub missing: bool,
    /// Work Time is turned off, so nothing was read.
    pub off: bool,
}

const ON_KEY: &CStr = c"ArkiesWorkOn.v1";
const BAR_KEY: &CStr = c"ArkiesWorkInBar.v1";
const ITEM_NAME: &CStr = c"Arkies.Work.v1";
pub const ON_TAG: isize = 1;
pub const BAR_TAG: isize = 2;

/// Does Arkies read Hysn's files?
pub fn is_on() -> bool {
    available() && unsafe { preference(ON_KEY, 1) } != 0
}
/// Is today's work shown among the icons inside Arkies?
pub fn in_bar() -> bool {
    (unsafe { preference(BAR_KEY, 1) }) != 0
}

thread_local! {
    static SHOWN: RefCell<Shown> = RefCell::new(Shown::default());
    static ITEM: Cell<Option<(Id, Id)>> = const { Cell::new(None) };
}

fn folder() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    let path = PathBuf::from(home)
        .join("Library/Application Support/HYSN Internal App/prod/activity");
    Some(path)
}
/// The newest records, before Hysn moves them to the day file.
fn pending(folder: &std::path::Path) -> Option<String> {
    let file = folder.parent()?.join("pending/pending-current.jsonl");
    std::fs::read_to_string(file).ok()
}

/// Is Hysn Internal set up on this Mac? Only then is the page offered.
pub fn available() -> bool {
    folder().is_some_and(|f| f.is_dir())
}

unsafe fn local_offset() -> i64 {
    unsafe {
        let zone = send!(class(c"NSTimeZone"), c"localTimeZone" => Id);
        send!(zone, c"secondsFromGMT" => isize) as i64
    }
}

/// Reads today's and yesterday's files again, if Work Time is on.
pub fn refresh() {
    if !is_on() {
        SHOWN.replace(Shown {
            off: true,
            ..Shown::default()
        });
        draw_item();
        return;
    }
    let Some(folder) = folder() else { return };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let offset = unsafe { local_offset() };
    let local_day = (now + offset).div_euclid(86_400);
    let day_start = local_day * 86_400 - offset;
    // Hysn names files by date, so a local day can span two of them.
    let mut texts: Vec<String> = [local_day - 1, local_day]
        .iter()
        .filter_map(|day| {
            std::fs::read_to_string(folder.join(format!("records-{}.jsonl", date_of(*day)))).ok()
        })
        .collect();
    let missing = texts.is_empty();
    texts.extend(pending(&folder));
    let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
    let shown = Shown {
        today: today(&refs, day_start),
        offset,
        updated: Some(now),
        missing,
        off: false,
    };
    SHOWN.replace(shown);
    draw_item();
}

pub fn with<T>(f: impl FnOnce(&Shown) -> T) -> T {
    SHOWN.with_borrow(f)
}

/// "9:05" on the local clock.
pub fn clock(time: i64, offset: i64) -> String {
    let minutes = (time + offset).rem_euclid(86_400) / 60;
    format!("{}:{:02}", minutes / 60, minutes % 60)
}

pub unsafe fn redraw(view: Id) {
    unsafe { send!(view, c"setNeedsDisplay:" => (), flag(true) => ObjcBool) };
}


/// "7h 46m" for the menu bar.
fn short(seconds: i64) -> String {
    let minutes = seconds.max(0) / 60;
    match minutes / 60 {
        0 => format!("{}m", minutes % 60),
        h => format!("{h}h {:02}m", minutes % 60),
    }
}

/// The parts shown in the menu bar: a small label over each value. Only the
/// work time; the page has the rest.
fn parts(s: &Shown) -> Vec<(&'static str, String)> {
    let t = &s.today;
    if s.missing || t.first.is_none() {
        return vec![("WORK", "\u{2013}".into())];
    }
    vec![("WORK", short(t.work_seconds))]
}

/// Adds or removes the menu bar item to match the two switches.
pub unsafe fn sync(ui: Ui) {
    unsafe {
        let wanted = is_on() && in_bar();
        match (wanted, ITEM.get()) {
            (false, Some((item, _))) => {
                ITEM.set(None);
                remove_status_item(ui.bar, item);
            }
            (true, None) => {
                // Left of the divider, so it shows when the bat is clicked.
                let place = super::inside_place();
                if let Some((item, button)) = new_status_item(ui.bar, ITEM_NAME, place) {
                    send!(button, c"setTarget:" => (), ui.target => Id);
                    send!(button, c"setAction:" => (), selector(c"workClick:") => Sel);
                    super::send_on_both_clicks(button);
                    ITEM.set(Some((item, button)));
                }
            }
            _ => {}
        }
    }
    refresh();
}

fn draw_item() {
    const LABEL: (f64, f64) = (7.5, SEMIBOLD);
    const VALUE: (f64, f64) = (11.0, MEDIUM);
    const GAP: f64 = 8.0;
    const WHITE: u32 = 0xffffff;
    let Some((item, button)) = ITEM.get() else {
        return;
    };
    unsafe {
        let dark = stats_items::is_dark(button);
        let c = Canvas { dark, live: true };
        let parts = with(parts);
        let widths: Vec<f64> = parts
            .iter()
            .map(|(label, value)| c.width(label, LABEL).max(c.width(value, VALUE)).ceil())
            .collect();
        let width = widths.iter().sum::<f64>() + GAP * (parts.len() as f64 - 1.0) + 2.0;
        let size = Size {
            width,
            height: 22.0,
        };
        let image = stats_items::picture(size, || {
            let mut x = 1.0;
            for ((label, value), w) in parts.iter().zip(&widths) {
                // Always white, whatever the menu bar looks like.
                c.text((x, 1.0), label, LABEL, Color::Rgb(WHITE, 0.75));
                c.text((x, 8.0), value, VALUE, Color::Rgb(WHITE, 1.0));
                x += w + GAP;
            }
        });
        send!(button, c"setImage:" => (), image => Id);
        send!(image, c"release" => ());
        send!(item, c"setLength:" => (), width => f64);
        let spoken: Vec<String> = parts.iter().map(|(l, v)| format!("{l} {v}")).collect();
        let spoken = format!("Work time today: {}", spoken.join(", "));
        if let Ok(spoken) = CString::new(spoken) {
            send!(button, c"setToolTip:" => (), text(&spoken) => Id);
            send!(button, c"setAccessibilityLabel:" => (), text(&spoken) => Id);
        }
    }
}

/// A click opens the Work Time page; a right-click opens the Arkies menu.
pub extern "C" fn click(target: Id, cmd: Sel, button: Id) {
    unsafe {
        if wants_menu() {
            if let Some((item, _)) = ITEM.get() {
                pop_menu(item, button);
            }
            return;
        }
    }
    super::window::open_work(target, cmd, button);
}

/// Flips one of the two switches on the Work Time page.
pub extern "C" fn choice(_: Id, _: Sel, sender: Id) {
    unsafe {
        match send!(sender, c"tag" => isize) {
            ON_TAG => save_preference(ON_KEY, isize::from(!is_on())),
            BAR_TAG => save_preference(BAR_KEY, isize::from(!in_bar())),
            _ => return,
        }
        if let Some(ui) = super::ui() {
            sync(ui);
        }
    }
    super::window::work_changed();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_bar_values_are_short() {
        assert_eq!(short(0), "0m");
        assert_eq!(short(45 * 60), "45m");
        assert_eq!(short(7 * 3600 + 5 * 60), "7h 05m");
    }

    #[test]
    fn the_item_shows_only_the_work_time() {
        let mut s = Shown::default();
        assert_eq!(parts(&s), vec![("WORK", "\u{2013}".to_string())]);
        s.today = Today {
            work_seconds: 7 * 3600 + 46 * 60,
            break_seconds: 3 * 3600,
            score: Some(25.2),
            first: Some(1),
            ..Today::default()
        };
        assert_eq!(parts(&s), vec![("WORK", "7h 46m".to_string())]);
    }
}
