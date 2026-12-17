//! The Arkies window. Runs on the main thread; theme.rs draws the controls.
#![deny(unsafe_op_in_unsafe_fn)]

use super::{
    add_item, apps, class, work_panel,
    draw::rect,
    flag, objc_msgSend, selector, system_panel, text,
    theme::{self, HEIGHT, QUIET, SIDEBAR, TEXT},
    Id, ObjcBool, Rect, Sel, Ui, View, NIL,
};
use arkies::{Layout, REHIDE_CHOICES};
use std::{
    cell::Cell,
    ffi::{CStr, CString},
};

const WIDTH: f64 = 760.0;
const LEFT: f64 = 32.0;
const INNER: f64 = WIDTH - SIDEBAR - 2.0 * LEFT;
/// Rows in the app list. The menu shows any others.
const ITEMS: usize = 12;
const ITEMS_PAGE: usize = 1;
const WORK_PAGE: usize = 2;
const MODE_TAG: isize = 800;
const DURATION_TAG: isize = 810;

#[link(name = "ServiceManagement", kind = "framework")]
extern "C" {}

const WELCOMED_KEY: &CStr = c"ArkiesWelcomed.v5";

/// The login item for this app. Needs macOS 13; null on older versions.
unsafe fn login_item() -> Id {
    unsafe {
        let service = class(c"SMAppService");
        if service.is_null() {
            service
        } else {
            send!(service, c"mainAppService" => Id)
        }
    }
}

/// macOS owns this setting, so read it back instead of storing a copy.
unsafe fn show_login_state(w: Controls) {
    unsafe {
        let item = login_item();
        let status = if item.is_null() {
            0
        } else {
            send!(item, c"status" => isize)
        };
        send!(w.login, c"setEnabled:" => (), flag(!item.is_null()) => ObjcBool);
        send!(w.login, c"setState:" => (), isize::from(status == 1) => isize);
        string(
            w.login_note,
            match (item.is_null(), status) {
                (true, _) => "Needs macOS 13 or later.",
                (_, 2) => "Allow Arkies in System Settings, under General, Login Items.",
                _ => "Arkies starts in the menu bar when you log in.",
            },
        );
    }
}

pub(super) extern "C" fn change_login(_: Id, _: Sel, sender: Id) {
    unsafe {
        let item = login_item();
        if !item.is_null() {
            let _ = if send!(sender, c"state" => isize) == 1 {
                send!(item, c"registerAndReturnError:" => ObjcBool, NIL => Id)
            } else {
                send!(item, c"unregisterAndReturnError:" => ObjcBool, NIL => Id)
            };
        }
        if let Some(w) = WINDOW.get() {
            show_login_state(w);
        }
    }
}

#[derive(Clone, Copy)]
struct Controls {
    app: Id,
    window: Id,
    nav: [Id; 6],
    pages: [Id; 6],
    organizer: Id,
    organizer_status: Id,
    toggle: Id,
    arrange: Id,
    hover: Id,
    rehide: [Id; 5],
    styles: [Id; 17],
    stats_switch: Id,
    tiles: [Id; 6],
    stats_options: [Id; 2],
    awake_switch: Id,
    awake_state: Id,
    modes: [Id; 2],
    durations: [Id; 5],
    awake_button: Id,
    login: Id,
    login_note: Id,
    work: Id,
    work_note: Id,
    work_switch: Id,
    work_bar: Id,
    items: [Id; ITEMS],
    items_status: Id,
    allow: [Id; 4],
    permission_note: Id,
    available: bool,
}

thread_local! {
    static WINDOW: Cell<Option<Controls>> = const { Cell::new(None) };
    /// The Keep Awake mode and duration to use for the next start.
    static AWAKE: Cell<(isize, isize)> = const { Cell::new((0, 1)) };
}

unsafe fn string(obj: Id, value: &str) {
    if let Ok(value) = CString::new(value) {
        unsafe {
            send!(obj, c"setStringValue:" => (), text(&value) => Id);
        }
    }
}

unsafe fn add(parent: Id, view: Id) -> Id {
    unsafe {
        send!(parent, c"addSubview:" => (), view => Id);
        send!(view, c"release" => ());
        view
    }
}

unsafe fn plain(parent: Id, kind: &CStr, frame: Rect) -> Id {
    unsafe {
        let view = send!(class(kind), c"alloc" => Id);
        add(
            parent,
            send!(view, c"initWithFrame:" => Id, frame => Rect),
        )
    }
}

pub(super) unsafe fn label(parent: Id, frame: Rect, title: &CStr, font: Id, color: super::draw::Color) -> Id {
    unsafe {
        let field = plain(parent, c"NSTextField", frame);
        send!(field, c"setStringValue:" => (), text(title) => Id);
        for off in [
            c"setEditable:",
            c"setSelectable:",
            c"setBezeled:",
            c"setDrawsBackground:",
        ] {
            send!(field, off => (), flag(false) => ObjcBool);
        }
        send!(field, c"setFont:" => (), font => Id);
        send!(field, c"setTextColor:" => (), theme::text_color(color) => Id);
        field
    }
}

/// A heading inside a page.
unsafe fn section(page: Id, y: f64, title: &CStr) {
    unsafe {
        let font = theme::body_font(13., true);
        label(page, rect(LEFT - 2., y, INNER, 18.), title, font, TEXT);
    }
}
unsafe fn note(page: Id, frame: Rect, title: &CStr) -> Id {
    unsafe { label(page, frame, title, theme::body_font(12., false), QUIET) }
}

pub(super) struct Button<'a> {
    pub kind: &'a CStr,
    pub title: &'a CStr,
    pub action: &'a CStr,
    pub tag: isize,
}
pub(super) unsafe fn button(ui: Ui, parent: Id, frame: Rect, b: Button) -> Id {
    unsafe {
        let view = plain(parent, b.kind, frame);
        send!(view, c"setTitle:" => (), text(b.title) => Id);
        send!(view, c"setBordered:" => (), flag(false) => ObjcBool);
        // A switch reads as a checkbox; other choices stay pressed in.
        let momentary = b.kind == theme::PRIMARY || b.kind == theme::SECONDARY;
        let behavior = match b.kind == theme::SWITCH {
            true => 3_usize,
            false if momentary => 7,
            false => 1,
        };
        send!(view, c"setButtonType:" => (), behavior => usize);
        send!(view, c"setFocusRingType:" => (), 1_usize => usize);
        send!(view, c"setAccessibilityLabel:" => (), text(b.title) => Id);
        send!(view, c"setTag:" => (), b.tag => isize);
        send!(view, c"setTarget:" => (), ui.target => Id);
        send!(view, c"setAction:" => (), selector(b.action) => Sel);
        theme::track_pointer(view);
        view
    }
}

/// Equal-width choices in one row.
unsafe fn chips<const N: usize>(
    ui: Ui,
    page: Id,
    (x, y, width): (f64, f64, f64),
    action: &CStr,
    choices: [(&CStr, isize); N],
) -> [Id; N] {
    const GAP: f64 = 6.0;
    let each = (width - GAP * (N - 1) as f64) / N as f64;
    let mut i = 0.0;
    choices.map(|(title, tag)| {
        let frame = rect(x + i * (each + GAP), y, each, 30.);
        i += 1.0;
        let kind = theme::CHIP;
        unsafe {
            button(
                ui,
                page,
                frame,
                Button {
                    kind,
                    title,
                    action,
                    tag,
                },
            )
        }
    })
}

/// A name and explanation with a switch at the right.
unsafe fn switch_row(
    ui: Ui,
    page: Id,
    y: f64,
    title: &CStr,
    detail: &CStr,
    action: &CStr,
    tag: isize,
) -> (Id, Id) {
    unsafe {
        section(page, y, title);
        let detail = note(page, rect(LEFT - 2., y + 19., INNER - 60., 17.), detail);
        let kind = theme::SWITCH;
        let switch = button(
            ui,
            page,
            rect(LEFT + INNER - 40., y + 5., 40., 26.),
            Button {
                kind,
                title,
                action,
                tag,
            },
        );
        (switch, detail)
    }
}

/// The page title, with one line about what the page does.
unsafe fn heading(page: Id, title: &CStr, detail: &CStr) {
    unsafe {
        let font = theme::title_font(30.);
        label(page, rect(LEFT - 2., 20., 400., 46.), title, font, TEXT);
        let font = theme::body_font(13., false);
        label(page, rect(LEFT - 2., 67., INNER - 60., 20.), detail, font, QUIET);
    }
}
/// Turns the whole feature on or off, level with the page title.
unsafe fn feature_switch(ui: Ui, page: Id, title: &CStr, action: &CStr, tag: isize) -> Id {
    let kind = theme::SWITCH;
    let frame = rect(LEFT + INNER - 40., 35., 40., 26.);
    unsafe {
        button(
            ui,
            page,
            frame,
            Button {
                kind,
                title,
                action,
                tag,
            },
        )
    }
}

pub(super) unsafe fn install(ui: Ui, available: bool) -> Result<(), &'static str> {
    unsafe {
        theme::install()?;
        const TITLED_CLOSE_MINIMIZE_FULL_CONTENT: usize = 1 | 2 | 4 | 1 << 15;
        let window = send!(class(c"NSWindow"), c"alloc" => Id);
        let window = send!(window, c"initWithContentRect:styleMask:backing:defer:" => Id,
            rect(0., 0., WIDTH, HEIGHT) => Rect, TITLED_CLOSE_MINIMIZE_FULL_CONTENT => usize,
            2_usize => usize, flag(false) => ObjcBool);
        if window.is_null() {
            return Err("could not create the Arkies window");
        }
        send!(window, c"setReleasedWhenClosed:" => (), flag(false) => ObjcBool);
        send!(window, c"setTitle:" => (), text(c"Arkies") => Id);
        send!(window, c"setTitleVisibility:" => (), 1_isize => isize);
        send!(window, c"setTitlebarAppearsTransparent:" => (), flag(true) => ObjcBool);
        send!(window, c"setMovableByWindowBackground:" => (), flag(true) => ObjcBool);
        theme::make_dark(window);
        send!(window, c"center" => ());
        let content = send!(window, c"contentView" => Id);
        let scene = plain(content, theme::BACKDROP, rect(0., 0., WIDTH, HEIGHT));

        // Work Time is offered only where Hysn Internal keeps its files.
        let has_work = work_panel::available();
        let mut y = 160.0;
        let mut index = 0;
        let nav = [
            c"Arkies",
            c"App Icons",
            c"Work Time",
            c"System Stats",
            c"Keep Awake",
            c"General",
        ]
        .map(|title| {
            let kind = theme::NAV;
            let action = c"showPage:";
            let tag = index;
            let b = button(
                ui,
                scene,
                rect(14., y, SIDEBAR - 28., 34.),
                Button {
                    kind,
                    title,
                    action,
                    tag,
                },
            );
            if index == WORK_PAGE as isize && !has_work {
                send!(b, c"setHidden:" => (), flag(true) => ObjcBool);
            } else {
                y += 38.0;
            }
            index += 1;
            b
        });
        let pages: [Id; 6] = std::array::from_fn(|_| {
            plain(
                scene,
                theme::PAGE,
                rect(SIDEBAR, 0., WIDTH - SIDEBAR, HEIGHT),
            )
        });
        let [bar, list, work_page, stat, wake, general] = pages;

        // Arkies: the menu bar icons
        heading(
            bar,
            c"Arkies",
            c"Keep other apps\u{2019} icons out of sight until you need them.",
        );
        let organizer =
            feature_switch(ui, bar, c"Hide other apps\u{2019} icons", c"changeOrganizer:", 0);
        let toggle = button(
            ui,
            bar,
            rect(LEFT, 104., 132., 32.),
            Button {
                kind: theme::PRIMARY,
                title: c"Show Icons",
                action: if available {
                    c"toggleIcons:"
                } else {
                    c"openSettings:"
                },
                tag: 0,
            },
        );
        let organizer_status = note(bar, rect(LEFT + 146., 103., INNER - 146., 34.), c"");
        let (hover, _) = switch_row(
            ui,
            bar,
            158.,
            c"Show on hover",
            c"Move the pointer to the menu bar to see hidden icons.",
            c"changeHover:",
            0,
        );
        section(bar, 214., c"Hide again after");
        let rehide = chips(
            ui,
            bar,
            (LEFT, 238., INNER),
            c"rehideChoice:",
            [
                (c"Never", super::REHIDE_TAG),
                (c"5 sec", super::REHIDE_TAG + 1),
                (c"15 sec", super::REHIDE_TAG + 2),
                (c"30 sec", super::REHIDE_TAG + 3),
                (c"1 min", super::REHIDE_TAG + 4),
            ],
        );
        section(bar, 292., c"Arkies icon");
        let icons = [
            (c"Bat", 110),
            (c"Split", 100),
            (c"Ellipsis", 101),
            (c"Chevron", 102),
            (c"Arrow", 105),
            (c"Door", 106),
            (c"Dot", 107),
            (c"Ice cube", 108),
            (c"Infinity", 109),
            (c"Sunglasses", 104),
            (c"Text", 103),
        ];
        let mut x = LEFT;
        let icons = icons.map(|(title, tag)| {
            let frame = rect(x, 316., 40., 36.);
            x += (INNER - 40.) / 10.;
            let b = button(
                ui,
                bar,
                frame,
                Button {
                    kind: theme::ICON_TILE,
                    title,
                    action: c"styleChoice:",
                    tag,
                },
            );
            send!(b, c"setToolTip:" => (), text(title) => Id);
            b
        });
        let half = (INNER - 26.) / 2.;
        section(bar, 372., c"Icon color");
        let tints = chips(
            ui,
            bar,
            (LEFT, 396., half),
            c"styleChoice:",
            [(c"Automatic", 200), (c"Mint", 201), (c"Amber", 202)],
        );
        let right = LEFT + half + 26.;
        let font = theme::body_font(13., true);
        label(bar, rect(right - 2., 372., half, 18.), c"Icon size", font, TEXT);
        let sizes = chips(
            ui,
            bar,
            (right, 396., half),
            c"styleChoice:",
            [(c"Small", 301), (c"Medium", 300), (c"Large", 302)],
        );
        section(bar, 452., c"Icons outside Arkies");
        note(
            bar,
            rect(LEFT - 2., 471., INNER - 150., 17.),
            c"Choose icons that always stay in the menu bar.",
        );
        button(
            ui,
            bar,
            rect(LEFT + INNER - 132., 455., 132., 32.),
            Button {
                kind: theme::SECONDARY,
                title: c"Choose Icons\u{2026}",
                action: c"showPage:",
                tag: ITEMS_PAGE as isize,
            },
        );

        // App Icons: the list needs permission; moving by hand does not.
        heading(
            list,
            c"App Icons",
            c"Choose which icons stay outside Arkies, in the menu bar.",
        );
        let items_status = note(list, rect(LEFT - 2., 108., INNER, 18.), c"");
        let items = std::array::from_fn(|i| {
            let width = (INNER - 10.) / 2.;
            let frame = rect(
                LEFT + (i % 2) as f64 * (width + 10.),
                136. + (i / 2) as f64 * 48.,
                width,
                40.,
            );
            button(
                ui,
                list,
                frame,
                Button {
                    kind: theme::APP_TILE,
                    title: c"",
                    action: c"flipItem:",
                    tag: apps::ITEM_TAG + i as isize,
                },
            )
        });
        let strong = theme::body_font(13., true);
        let allow = [
            label(
                list,
                rect(LEFT - 2., 108., INNER, 18.),
                c"Choose from a list (optional)",
                strong,
                TEXT,
            ),
            note(
                list,
                rect(LEFT - 2., 130., INNER, 52.),
                c"Arkies can list your menu bar apps and move their icons for you. macOS calls this permission Accessibility. It is a strong permission: Arkies uses it only to list and move menu bar icons.",
            ),
            button(
                ui,
                list,
                rect(LEFT, 194., 150., 32.),
                Button {
                    kind: theme::PRIMARY,
                    title: c"Allow Access\u{2026}",
                    action: c"allowAccess:",
                    tag: 0,
                },
            ),
            note(
                list,
                rect(LEFT - 2., 238., INNER, 34.),
                c"",
            ),
        ];
        section(list, 452., c"Move icons by hand");
        note(
            list,
            rect(LEFT - 2., 471., INNER - 150., 17.),
            c"Hold \u{2318} and drag them. This needs no permission.",
        );
        let arrange = button(
            ui,
            list,
            rect(LEFT + INNER - 132., 455., 132., 32.),
            Button {
                kind: theme::SECONDARY,
                title: c"Move by Hand\u{2026}",
                action: c"arrangeIcons:",
                tag: 0,
            },
        );

        // Work Time
        heading(
            work_page,
            c"Work Time",
            c"Today, from Hysn Internal on this Mac. No sign-in is used.",
        );
        let work_switch = feature_switch(
            ui,
            work_page,
            c"Work Time",
            c"workChoice:",
            work_panel::ON_TAG,
        );
        let (work_bar, _) = switch_row(
            ui,
            work_page,
            104.,
            c"Show in the menu bar",
            c"Show today\u{2019}s work time with the icons inside Arkies.",
            c"workChoice:",
            work_panel::BAR_TAG,
        );
        let work = plain(work_page, theme::WORK_VIEW, rect(LEFT, 160., INNER, 300.));
        let work_note = note(work_page, rect(LEFT - 2., 466., INNER - 120., 52.), c"");
        button(
            ui,
            work_page,
            rect(LEFT + INNER - 100., 470., 100., 32.),
            Button {
                kind: theme::SECONDARY,
                title: c"Refresh",
                action: c"workTick:",
                tag: 0,
            },
        );

        // System Stats
        heading(
            stat,
            c"System Stats",
            c"See how your Mac is doing. Readings never leave this Mac.",
        );
        let stats_switch = feature_switch(
            ui,
            stat,
            c"System Stats",
            c"moduleChoice:",
            system_panel::STATS_TAG,
        );
        section(stat, 108., c"Choose what to show in the menu bar");
        let names = [c"CPU", c"GPU", c"RAM", c"Disk", c"Network", c"Battery"];
        let tiles = std::array::from_fn(|i| {
            let width = (INNER - 20.) / 3.;
            let frame = rect(
                LEFT + (i % 3) as f64 * (width + 10.),
                134. + (i / 3) as f64 * 82.,
                width,
                72.,
            );
            button(
                ui,
                stat,
                frame,
                Button {
                    kind: theme::STAT_TILE,
                    title: names[i],
                    action: c"moduleChoice:",
                    tag: system_panel::MODULE_TAG + i as isize,
                },
            )
        });
        let (graphs, _) = switch_row(
            ui,
            stat,
            322.,
            c"Show graphs",
            c"Add a small history or level graph beside each value.",
            c"moduleChoice:",
            system_panel::GRAPHS_TAG,
        );
        let (inside, _) = switch_row(
            ui,
            stat,
            380.,
            c"Hide with other icons",
            c"Show stats only when you click the Arkies icon.",
            c"moduleChoice:",
            system_panel::INSIDE_TAG,
        );
        note(
            stat,
            rect(LEFT - 2., 456., INNER, 18.),
            c"Click a value in the menu bar to see more detail.",
        );

        // Keep Awake
        heading(
            wake,
            c"Keep Awake",
            c"Stop your Mac from going to sleep while you are away from it.",
        );
        let awake_switch = feature_switch(
            ui,
            wake,
            c"Keep Awake",
            c"moduleChoice:",
            system_panel::AWAKE_TAG,
        );
        section(wake, 108., c"What to keep awake");
        let modes = chips(
            ui,
            wake,
            (LEFT, 132., INNER),
            c"awakeOption:",
            [
                (c"Mac only", MODE_TAG),
                (c"Mac and display", MODE_TAG + 1),
            ],
        );
        section(wake, 186., c"For how long");
        let durations = chips(
            ui,
            wake,
            (LEFT, 210., INNER),
            c"awakeOption:",
            [
                (c"1 min", DURATION_TAG),
                (c"15 min", DURATION_TAG + 1),
                (c"30 min", DURATION_TAG + 2),
                (c"1 hour", DURATION_TAG + 3),
                (c"Until I stop it", DURATION_TAG + 4),
            ],
        );
        let awake_button = button(
            ui,
            wake,
            rect(LEFT, 270., 132., 32.),
            Button {
                kind: theme::PRIMARY,
                title: c"Start",
                action: c"windowAwake:",
                tag: 0,
            },
        );
        let awake_state = note(wake, rect(LEFT + 146., 278., INNER - 146., 18.), c"");
        note(
            wake,
            rect(LEFT - 2., 456., INNER, 34.),
            c"Keep Awake stops when the battery reaches 15% and power is not connected. Closing the lid still puts your Mac to sleep.",
        );

        // General
        heading(
            general,
            c"General",
            c"Arkies runs in the menu bar, with no Dock icon.",
        );
        let (login, login_note) = switch_row(
            ui,
            general,
            108.,
            c"Open at login",
            c"",
            c"changeLogin:",
            0,
        );
        section(general, 170., c"Permissions");
        let permission_note = note(general, rect(LEFT - 2., 190., INNER, 34.), c"");
        section(general, 244., c"Quit Arkies");
        note(
            general,
            rect(LEFT - 2., 264., INNER, 18.),
            c"Hidden icons come back when Arkies quits.",
        );
        button(
            ui,
            general,
            rect(LEFT, 294., 132., 32.),
            Button {
                kind: theme::SECONDARY,
                title: c"Quit Arkies",
                action: c"quitNook:",
                tag: 0,
            },
        );
        let version = CString::new(concat!("Version ", env!("CARGO_PKG_VERSION")));
        note(
            general,
            rect(LEFT - 2., 474., INNER, 18.),
            &version.unwrap_or_default(),
        );

        let mut styles = icons.into_iter().chain(tints).chain(sizes);
        let w = Controls {
            app: ui.app,
            window,
            nav,
            pages,
            organizer,
            organizer_status,
            toggle,
            arrange,
            hover,
            rehide,
            styles: std::array::from_fn(|_| styles.next().unwrap_or(NIL)),
            stats_switch,
            tiles,
            stats_options: [graphs, inside],
            awake_switch,
            awake_state,
            modes,
            durations,
            awake_button,
            login,
            login_note,
            work,
            work_note,
            work_switch,
            work_bar,
            items,
            items_status,
            allow,
            permission_note,
            available,
        };
        WINDOW.set(Some(w));
        if has_work {
            // Repeats for the life of the app; it reads nothing while Work Time is off.
            super::start_timer(30.0, ui.target, c"workTick:", true);
        }
        select_page(w, 0);
        show_awake_options(w);
        send!(window, c"recalculateKeyViewLoop" => ());
        let main = send!(class(c"NSMenu"), c"new" => Id);
        let root = send!(class(c"NSMenuItem"), c"new" => Id);
        send!(main,c"addItem:" => (),root => Id);
        let menu = send!(class(c"NSMenu"),c"alloc" => Id);
        let menu = send!(menu,c"initWithTitle:" => Id,text(c"Arkies") => Id);
        add_item(menu, c"Open Arkies", c"openArkies:", c",", ui.target);
        add_item(menu, c"Close Window", c"performClose:", c"w", NIL);
        add_item(menu, c"Quit Arkies", c"quitNook:", c"q", ui.target);
        send!(root,c"setSubmenu:" => (),menu => Id);
        send!(ui.app,c"setMainMenu:" => (),main => Id);
        send!(menu,c"release" => ());
        send!(root,c"release" => ());
        send!(main,c"release" => ());
        system_panel::refresh_views();
        Ok(())
    }
}

unsafe fn select_page(w: Controls, index: usize) {
    unsafe {
        for (i, (nav, page)) in w.nav.into_iter().zip(w.pages).enumerate() {
            send!(nav, c"setState:" => (), isize::from(i == index) => isize);
            send!(page, c"setHidden:" => (), flag(i != index) => ObjcBool);
        }
    }
}
pub(super) extern "C" fn show_page(_: Id, _: Sel, sender: Id) {
    if let Some(w) = WINDOW.get() {
        unsafe {
            let tag = send!(sender, c"tag" => isize);
            select_page(w, usize::try_from(tag).unwrap_or(0));
            apps::scan();
            update_work(w);
        }
    }
}

unsafe fn set(control: Id, on: bool, enabled: bool) {
    unsafe {
        send!(control, c"setState:" => (), isize::from(on) => isize);
        send!(control, c"setEnabled:" => (), flag(enabled) => ObjcBool);
        send!(control, c"setNeedsDisplay:" => (), flag(true) => ObjcBool);
    }
}
unsafe fn set_button_title(control: Id, title: &CStr) {
    unsafe {
        send!(control, c"setTitle:" => (), text(title) => Id);
        send!(control, c"setAccessibilityLabel:" => (), text(title) => Id);
    }
}

pub(super) unsafe fn render(v: View) {
    let Some(w) = WINDOW.get() else { return };
    let enabled = !v.ui.divider.is_null();
    let has_icon = !v.ui.toggle_button.is_null();
    unsafe {
        for b in w.styles {
            let tag = send!(b, c"tag" => isize);
            let chosen = tag == 100 + v.appearance.icon as isize
                || tag == 200 + v.appearance.tint as isize
                || tag == 300 + v.appearance.profile as isize;
            set(b, chosen, has_icon);
        }
        set(w.organizer, enabled, w.available);
        set(w.hover, v.hover, enabled);
        for (b, seconds) in w.rehide.into_iter().zip(REHIDE_CHOICES) {
            set(b, seconds == v.rehide, enabled);
        }
        set(w.toggle, false, enabled || !w.available);
        let title = if !w.available {
            c"Open Settings"
        } else if v.layout == Layout::Hidden {
            c"Show Icons"
        } else {
            c"Hide Icons"
        };
        set_button_title(w.toggle, title);
        let choosing = super::arrange::is_open();
        set(w.arrange, false, enabled);
        let title = if choosing {
            c"Done"
        } else {
            c"Move by Hand\u{2026}"
        };
        set_button_title(w.arrange, title);
        let status = if !has_icon && w.available {
            "macOS did not show the Arkies icon. Quit Arkies and open it again."
        } else if !w.available {
            "This version of macOS manages menu bar icons itself. Choose them in System Settings."
        } else if v.misplaced {
            "Arkies could not hide the icons. Click Hide Icons to try again."
        } else if !enabled {
            "Off. All icons stay in the menu bar."
        } else if choosing {
            "Hold \u{2318} and drag icons past the Arkies icon."
        } else if v.layout == Layout::Hidden {
            "Icons are hidden. Click the Arkies icon to show them."
        } else {
            "Icons are visible. Click the Arkies icon to hide them."
        };
        string(w.organizer_status, status);
        // Center one or two lines beside the button.
        let two_lines = status.chars().count() > 60;
        let (y, height) = if two_lines { (103., 34.) } else { (112., 18.) };
        let frame = rect(LEFT + 146., y, INNER - 146., height);
        send!(w.organizer_status, c"setFrame:" => (), frame => Rect);
    }
}

/// Reads Hysn's files again while the Work Time page is in view.
unsafe fn update_work(w: Controls) {
    unsafe {
        let shown = send!(w.pages[WORK_PAGE], c"isHidden" => ObjcBool) == flag(false);
        if !shown || !is_visible() || !work_panel::available() {
            return;
        }
        let on = work_panel::is_on();
        set(w.work_switch, on, true);
        set(w.work_bar, on && work_panel::in_bar(), on);
        work_panel::refresh();
        work_panel::redraw(w.work);
        if !on {
            string(
                w.work_note,
                "While Work Time is off, Arkies does not read Hysn\u{2019}s files.",
            );
            return;
        }
        let updated = work_panel::with(|s| {
            s.updated.map(|t| work_panel::clock(t, s.offset)).unwrap_or_default()
        });
        string(
            w.work_note,
            &format!(
                "Updated {updated}, and every 30 seconds. Hysn works out productivity on its own server, so it is not here. Active share is Arkies\u{2019}s own measure: active time out of your working day."
            ),
        );
    }
}
/// Opens the window on the Work Time page, from the Arkies menu.
pub(super) extern "C" fn open_work(target: Id, cmd: Sel, sender: Id) {
    open(target, cmd, sender);
    if let Some(w) = WINDOW.get() {
        unsafe {
            select_page(w, WORK_PAGE);
            update_work(w);
        }
    }
}
/// Every 30 seconds, and from Refresh: new numbers for the menu bar and the page.
pub(super) extern "C" fn work_tick(_: Id, _: Sel, _: Id) {
    work_panel::refresh();
    work_changed();
}
/// Shows the current switches and numbers, if the page is in view.
pub(super) fn work_changed() {
    if let Some(w) = WINDOW.get() {
        unsafe { update_work(w) };
    }
}

pub(super) fn is_visible() -> bool {
    WINDOW
        .get()
        .is_some_and(|w| unsafe { send!(w.window, c"isVisible" => ObjcBool) } == flag(true))
}

/// Shows the app list, or how to allow it.
pub(super) fn show_items(entries: &[apps::Entry], usable: bool) {
    let Some(w) = WINDOW.get() else { return };
    let allowed = apps::is_allowed();
    unsafe {
        let hide = |view: Id, hidden: bool| {
            send!(view, c"setHidden:" => (), flag(hidden) => ObjcBool);
        };
        for (i, tile) in w.items.into_iter().enumerate() {
            let entry = entries.get(i).filter(|_| allowed);
            hide(tile, entry.is_none());
            if let Some(entry) = entry {
                let name = CString::new(entry.item.name.as_str()).unwrap_or_default();
                set_button_title(tile, &name);
                set(tile, entry.outside, usable && !apps::is_moving());
            }
        }
        hide(w.items_status, !allowed);
        let more = entries.len().saturating_sub(ITEMS);
        let status = if !usable {
            "Turn on Arkies on the Arkies page to move icons.".into()
        } else if more > 0 && !apps::is_moving() {
            format!("{more} more: right-click the Arkies icon, Keep outside Arkies.")
        } else {
            apps::status()
        };
        string(w.items_status, &status);
        for view in w.allow {
            hide(view, allowed);
        }
        string(
            w.allow[3],
            if apps::was_asked() {
                "Turn on Arkies in the Accessibility list. If it is already on, for example after an update, remove it with the \u{2212} button and add Arkies again."
            } else {
                ""
            },
        );
        string(
            w.permission_note,
            if allowed {
                "Accessibility is on. Arkies uses it only to list and move menu bar icons. You can turn it off in System Settings, under Privacy & Security."
            } else {
                "None needed. Accessibility is optional: it lets you choose app icons from a list, on the App Icons page."
            },
        );
    }
}

pub(super) fn update_stats(shown: system_panel::Shown, awake: &str, valid: bool, active: bool) {
    let Some(w) = WINDOW.get() else { return };
    unsafe {
        for b in w.tiles.into_iter().chain(w.stats_options) {
            let on = system_panel::is_chosen(send!(b, c"tag" => isize), shown);
            set(b, on, valid && shown.stats_on);
        }
        set(w.stats_switch, shown.stats_on, valid);
        set(w.awake_switch, shown.awake_on, valid);
        let can_use = valid && shown.awake_on;
        for b in w.modes.into_iter().chain(w.durations) {
            // A running session keeps the choices it started with.
            send!(b, c"setEnabled:" => (), flag(can_use && !active) => ObjcBool);
        }
        send!(w.awake_button, c"setEnabled:" => (), flag(can_use) => ObjcBool);
        set_button_title(w.awake_button, if active { c"Stop" } else { c"Start" });
        string(w.awake_state, awake);
    }
}

unsafe fn show_awake_options(w: Controls) {
    let (mode, duration) = AWAKE.get();
    for (i, b) in w.modes.into_iter().enumerate() {
        unsafe { send!(b, c"setState:" => (), isize::from(i as isize == mode) => isize) };
    }
    for (i, b) in w.durations.into_iter().enumerate() {
        unsafe { send!(b, c"setState:" => (), isize::from(i as isize == duration) => isize) };
    }
}
pub(super) extern "C" fn awake_option(_: Id, _: Sel, sender: Id) {
    let Some(w) = WINDOW.get() else { return };
    let (mode, duration) = AWAKE.get();
    unsafe {
        let tag = send!(sender, c"tag" => isize);
        AWAKE.set(if tag >= DURATION_TAG {
            (mode, tag - DURATION_TAG)
        } else {
            (tag - MODE_TAG, duration)
        });
        show_awake_options(w);
    }
}

/// Starts the chosen session, or stops the one that is running.
pub(super) extern "C" fn awake(_: Id, _: Sel, _: Id) {
    let (mode, duration) = AWAKE.get();
    system_panel::set_awake(if system_panel::is_awake() {
        600
    } else {
        610 + mode * 10 + duration
    });
}

pub(super) extern "C" fn open(_: Id, _: Sel, _: Id) {
    if let Some(w) = WINDOW.get() {
        unsafe {
            show_login_state(w);
            apps::scan();
            update_work(w);
            // A menu bar app is not active by itself, so ask to come forward.
            send!(w.app, c"activateIgnoringOtherApps:" => (), flag(true) => ObjcBool);
            send!(w.window, c"deminiaturize:" => (), NIL => Id);
            send!(w.window, c"makeKeyAndOrderFront:" => (), NIL => Id);
            send!(w.window, c"orderFrontRegardless" => ());
        }
    }
}

/// Shows the window on the first run only. Later it opens from the menu, or
/// when the user opens Arkies again in Finder.
pub(super) extern "C" fn did_finish_launching(target: Id, cmd: Sel, _: Id) {
    unsafe {
        if super::preference(WELCOMED_KEY, 0) == 0 {
            super::save_preference(WELCOMED_KEY, 1);
            open(target, cmd, NIL);
        }
    }
}

pub(super) extern "C" fn reopen(target: Id, cmd: Sel, _: Id, _: ObjcBool) -> ObjcBool {
    open(target, cmd, NIL);
    flag(false)
}
