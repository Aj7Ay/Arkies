//! Local sampling, stats preferences and explicitly requested idle assertions.
#![deny(unsafe_op_in_unsafe_fn)]
use super::{
    add_item, class, flag, objc_msgSend, preference, save_preference, selector, start_timer,
    stats_items, text, Id, ObjcBool, Sel, NIL,
};
use crate::darwin::{self, Awake, Host, Network, Processes};
use arkies::system::{
    awake_choice, format_memory, format_time, low_battery,
    migrate_readout, AwakeMode, Battery, CpuLoad, History, Module, Ram,
};
use std::{cell::RefCell, ffi::CString, time::Instant};

const SAMPLE_SECONDS: f64 = 2.0;
const OLD_READOUT_KEY: &std::ffi::CStr = c"MenuNookReadout.v3";
const MODULES_KEY: &std::ffi::CStr = c"ArkiesModules.v5";
const GRAPHS_KEY: &std::ffi::CStr = c"ArkiesGraphs.v5";
const INSIDE_KEY: &std::ffi::CStr = c"ArkiesStatsInside.v6";
const STATS_KEY: &std::ffi::CStr = c"ArkiesStatsOn.v6";
const AWAKE_KEY: &std::ffi::CStr = c"ArkiesKeepAwakeOn.v6";
pub(super) const GRAPHS_TAG: isize = 510;
pub(super) const INSIDE_TAG: isize = 511;
pub(super) const STATS_TAG: isize = 512;
pub(super) const AWAKE_TAG: isize = 513;

/// The saved choices on the stats and Keep Awake pages.
#[derive(Clone, Copy, Default)]
pub(super) struct Shown {
    pub modules: isize,
    pub graphs: bool,
    pub inside: bool,
    /// Off stops all stats readings and removes them from the menu bar.
    pub stats_on: bool,
    /// Off ends any session and removes Keep Awake from the menu.
    pub awake_on: bool,
}
pub(super) const MODULE_TAG: isize = 500;

#[link(name = "Foundation", kind = "framework")]
extern "C" {
    static NSFileSystemSize: Id;
    static NSFileSystemFreeSize: Id;
}

#[derive(Clone, Default)]
pub(super) struct Snapshot {
    pub cpu: Option<CpuLoad>,
    pub cores: Vec<f64>,
    pub load: Option<[f64; 3]>,
    pub gpu: Option<u8>,
    pub ram: Option<Ram>,
    pub swap: Option<u64>,
    pub pressure: Option<&'static str>,
    /// Free and total bytes.
    pub disk: Option<(u64, u64)>,
    pub disk_read: Option<f64>,
    pub disk_write: Option<f64>,
    pub net_down: Option<f64>,
    pub net_up: Option<f64>,
    pub battery: Option<Battery>,
    pub cycles: Option<u64>,
    pub uptime: Option<u64>,
}

pub(super) struct Panel {
    host: Host,
    pub network: Network,
    processes: Processes,
    pub snapshot: Snapshot,
    pub cpu_history: History,
    pub gpu_history: History,
    pub ram_history: History,
    pub read_history: History,
    pub write_history: History,
    pub down_history: History,
    pub up_history: History,
    pub net_total: (u64, u64),
    pub top_cpu: Vec<(String, String)>,
    pub top_memory: Vec<(String, String)>,
    pub shown: Shown,
    disk_bytes: Option<(u64, u64)>,
    sampled: Option<Instant>,
    choices: [Id; 9],
    awake_menu: Id,
    awake_status: Id,
    awake_stop: Id,
    awake: Option<Awake>,
    notice: Option<&'static str>,
    samples: u64,
    timer: Id,
}

thread_local! {
    static SYSTEM: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

pub(super) fn with<T>(read: impl FnOnce(&Panel) -> T) -> Option<T> {
    SYSTEM.with(|p| p.try_borrow().ok()?.as_ref().map(read))
}

unsafe fn set_title(item: Id, message: &str) {
    if let Ok(value) = CString::new(message) {
        unsafe {
            send!(item,c"setTitle:" => (),text(&value)=>Id);
        }
    }
}

unsafe fn disk_space() -> Option<(u64, u64)> {
    unsafe {
        let mgr = send!(class(c"NSFileManager"),c"defaultManager"=>Id);
        for path in [c"/System/Volumes/Data", c"/"] {
            let info =
                send!(mgr,c"attributesOfFileSystemForPath:error:"=>Id,text(path)=>Id,NIL=>Id);
            if info.is_null() {
                continue;
            }
            let size = send!(info,c"objectForKey:"=>Id,NSFileSystemSize=>Id);
            let free = send!(info,c"objectForKey:"=>Id,NSFileSystemFreeSize=>Id);
            if size.is_null() || free.is_null() {
                continue;
            }
            let size = send!(size,c"unsignedLongLongValue"=>u64);
            let free = send!(free,c"unsignedLongLongValue"=>u64);
            if size > 0 && free <= size {
                return Some((free, size));
            }
        }
    }
    None
}

pub(super) fn is_awake() -> bool {
    with(|p| p.awake.is_some()).unwrap_or(false)
}

fn redraw() {
    let values = with(|p| {
        let line = match p.awake.as_ref() {
            Some(w) => {
                let who = match w.mode {
                    AwakeMode::Mac => "Your Mac",
                    AwakeMode::Display => "Your Mac and display",
                };
                let verb = match w.mode {
                    AwakeMode::Mac => "stays",
                    AwakeMode::Display => "stay",
                };
                let span = w.remaining().map_or_else(
                    || "until you stop it".into(),
                    |d| {
                        let left = d.as_secs().saturating_add(u64::from(d.subsec_nanos() > 0));
                        format!("for {}", format_time(left))
                    },
                );
                p.notice
                    .map_or_else(|| format!("{who} {verb} awake {span}"), String::from)
            }
            None if !p.shown.awake_on => "Use the switch at the top to turn on Keep Awake.".into(),
            None => p.notice.unwrap_or("Your Mac can sleep as usual.").into(),
        };
        (
            p.choices,
            p.awake_status,
            p.awake_stop,
            p.awake.is_some(),
            p.shown,
            (line, p.awake_menu),
        )
    });
    if let Some((choices, awake_status, stop, active, shown, (line, awake_menu))) = values {
        // SAFETY: owned by the app's menus on the main thread.
        unsafe {
            super::window::update_stats(shown, &line, true, active);
            for item in choices {
                let tag = send!(item, c"tag" => isize);
                let on = is_chosen(tag, shown);
                send!(item, c"setState:" => (), isize::from(on) => isize);
                let usable = tag == STATS_TAG || shown.stats_on;
                send!(item, c"setEnabled:" => (), flag(usable) => ObjcBool);
            }
            send!(awake_menu, c"setHidden:" => (), flag(!shown.awake_on) => ObjcBool);
            set_title(awake_status, &line);
            send!(stop, c"setEnabled:" => (), flag(active) => ObjcBool);
        }
        stats_items::refresh();
        super::refresh_caption();
    } else {
        super::window::update_stats(
            Shown::default(),
            "Keep Awake could not start. Quit Arkies and open it again.",
            false,
            false,
        );
    }
}

/// Does this checkbox or menu item tag match the saved stats choices?
pub(super) fn is_chosen(tag: isize, shown: Shown) -> bool {
    match tag {
        GRAPHS_TAG => shown.graphs,
        INSIDE_TAG => shown.inside,
        STATS_TAG => shown.stats_on,
        AWAKE_TAG => shown.awake_on,
        _ => Module::decode(tag - MODULE_TAG).is_some_and(|m| shown.modules & m.bit() != 0),
    }
}

pub(super) fn refresh_views() {
    redraw();
}

fn release(p: &mut Panel) -> bool {
    if let Some(w) = p.awake.as_mut() {
        if let Err(e) = w.stop() {
            p.notice = Some(e);
            return false;
        }
    }
    p.awake = None;
    true
}

impl Panel {
    /// Modules to show now: none while stats are off.
    pub fn modules(&self) -> isize {
        if self.shown.stats_on {
            self.shown.modules
        } else {
            0
        }
    }

    /// Forgets old readings, so a pause does not distort rates or graphs.
    fn restart_stats(&mut self) {
        self.host = Host::new();
        self.network = Network::default();
        self.snapshot = Snapshot::default();
        self.disk_bytes = None;
        self.sampled = None;
        self.samples = 0;
        for history in [
            &mut self.cpu_history,
            &mut self.gpu_history,
            &mut self.ram_history,
            &mut self.read_history,
            &mut self.write_history,
            &mut self.down_history,
            &mut self.up_history,
        ] {
            *history = History::default();
        }
    }

    fn sample(&mut self, physical: u64) {
        let now = Instant::now();
        let seconds = self
            .sampled
            .replace(now)
            .map(|t| now.duration_since(t).as_secs_f64())
            .filter(|&s| s > 0.1);
        let rate = |bytes: u64| seconds.map(|s| bytes as f64 / s);

        let s = &mut self.snapshot;
        s.cpu = self.host.cpu();
        s.cores = self.host.cores();
        s.load = darwin::load_average();
        s.gpu = darwin::gpu();
        s.ram = self.host.ram(physical);
        s.swap = darwin::swap_used();
        s.pressure = darwin::memory_pressure();
        s.battery = darwin::battery();
        if self.samples % 8 == 0 {
            s.disk = unsafe { disk_space() };
            s.cycles = darwin::battery_cycles();
        }
        let bytes = darwin::disk_bytes();
        let moved = bytes.zip(self.disk_bytes).map(|(new, old)| {
            // An ejected disk takes its count with it; that is not activity.
            (new.0.saturating_sub(old.0), new.1.saturating_sub(old.1))
        });
        self.disk_bytes = bytes;
        s.disk_read = moved.and_then(|m| rate(m.0));
        s.disk_write = moved.and_then(|m| rate(m.1));
        let moved = self.network.sample();
        s.net_down = moved.and_then(|m| rate(m.0));
        s.net_up = moved.and_then(|m| rate(m.1));
        if let Some((down, up)) = moved {
            self.net_total.0 += down;
            self.net_total.1 += up;
        }

        // The first CPU and rate readings need an earlier sample.
        if seconds.is_some() {
            self.cpu_history.push(s.cpu.map(CpuLoad::busy));
            self.gpu_history.push(s.gpu.map(f64::from));
            self.ram_history
                .push(s.ram.map(|r| r.used() as f64 * 100.0 / r.total as f64));
            self.read_history.push(s.disk_read);
            self.write_history.push(s.disk_write);
            self.down_history.push(s.net_down);
            self.up_history.push(s.net_up);
        }
        self.sample_processes();
    }

    // Walking every process costs more, so do it only for an open panel.
    fn sample_processes(&mut self) {
        if !matches!(
            stats_items::open_module(),
            Some(Module::Cpu | Module::Ram)
        ) {
            self.processes = Processes::default();
            self.top_cpu.clear();
            self.top_memory.clear();
            return;
        }
        let mut found = self.processes.sample();
        found.sort_by_key(|p| std::cmp::Reverse(p.memory));
        let top = found.iter().take(5);
        self.top_memory = top
            .map(|p| (p.name.clone(), format_memory(p.memory)))
            .collect();
        found.retain(|p| p.cpu.is_some());
        found.sort_by(|a, b| b.cpu.unwrap_or(0.0).total_cmp(&a.cpu.unwrap_or(0.0)));
        let top = found.iter().take(5);
        self.top_cpu = top
            .map(|p| (p.name.clone(), format!("{:.1}%", p.cpu.unwrap_or(0.0))))
            .collect();
    }
}

pub(super) fn sample_processes() {
    SYSTEM.with(|slot| {
        if let Ok(mut slot) = slot.try_borrow_mut() {
            if let Some(p) = slot.as_mut() {
                p.sample_processes();
            }
        }
    });
}

pub(super) extern "C" fn timer_tick(_: Id, _: Sel, _: Id) {
    SYSTEM.with(|slot| {
        let Ok(mut slot) = slot.try_borrow_mut() else {
            return;
        };
        let Some(p) = slot.as_mut() else {
            return;
        };
        // This callback runs in AppKit's main loop. All calls read local counters.
        let (physical, uptime) = unsafe {
            let process = send!(class(c"NSProcessInfo"),c"processInfo"=>Id);
            let bytes = send!(process,c"physicalMemory"=>u64);
            let elapsed = send!(process,c"systemUptime"=>f64);
            (
                bytes,
                (elapsed.is_finite() && elapsed >= 0.).then_some(elapsed as u64),
            )
        };
        if p.shown.stats_on {
            p.sample(physical);
            p.snapshot.uptime = uptime;
        } else if p.awake.is_some() {
            // Keep Awake still needs its low-battery check.
            p.snapshot.battery = darwin::battery();
        }
        p.samples = p.samples.wrapping_add(1);
        if let Some(w) = p.awake.as_ref() {
            if low_battery(p.snapshot.battery) {
                if release(p) {
                    p.notice = Some("Stopped because the battery is at 15% or lower.");
                }
            } else if w.remaining().is_some_and(|d| d.is_zero()) && release(p) {
                p.notice = Some("Time is up. Your Mac can sleep as usual.");
            }
        }
    });
    redraw();
}

pub(super) extern "C" fn awake_choice_action(_: Id, _: Sel, sender: Id) {
    // SAFETY: sender is one of our NSMenuItems.
    let tag = unsafe { send!(sender,c"tag"=>isize) };
    set_awake(tag);
}

pub(super) fn set_awake(tag: isize) {
    SYSTEM.with(|slot| {
        let Ok(mut slot) = slot.try_borrow_mut() else {
            return;
        };
        let Some(p) = slot.as_mut() else {
            return;
        };
        if tag == 600 {
            if release(p) {
                p.notice = None;
            }
            return;
        }
        let Some((mode, duration)) = awake_choice(tag) else {
            return;
        };
        if !p.shown.awake_on {
            return;
        }
        p.snapshot.battery = darwin::battery();
        if low_battery(p.snapshot.battery) {
            if release(p) {
                p.notice = Some("Connect power first. The battery is at 15% or lower.");
            }
            return;
        }
        if !release(p) {
            return;
        }
        match Awake::create(mode, duration) {
            Ok(w) => {
                p.awake = Some(w);
                p.notice = None;
            }
            Err(e) => p.notice = Some(e),
        }
    });
    redraw();
}

/// Flips one saved choice, from the menu or the window.
pub(super) extern "C" fn module_action(target: Id, cmd: Sel, sender: Id) {
    let tag = unsafe { send!(sender, c"tag" => isize) };
    let saved = SYSTEM.with(|slot| {
        let mut slot = slot.try_borrow_mut().ok()?;
        let p = slot.as_mut()?;
        match tag {
            GRAPHS_TAG => p.shown.graphs = !p.shown.graphs,
            INSIDE_TAG => p.shown.inside = !p.shown.inside,
            STATS_TAG => {
                p.shown.stats_on = !p.shown.stats_on;
                p.restart_stats();
            }
            AWAKE_TAG => {
                // Stay on if macOS did not end the session, so it can be retried.
                if !p.shown.awake_on || release(p) {
                    p.shown.awake_on = !p.shown.awake_on;
                    p.notice = None;
                }
            }
            _ => p.shown.modules ^= Module::decode(tag - MODULE_TAG)?.bit(),
        }
        Some(p.shown)
    });
    let Some(shown) = saved else {
        return;
    };
    unsafe {
        save_preference(MODULES_KEY, shown.modules);
        for (key, on) in [
            (GRAPHS_KEY, shown.graphs),
            (INSIDE_KEY, shown.inside),
            (STATS_KEY, shown.stats_on),
            (AWAKE_KEY, shown.awake_on),
        ] {
            save_preference(key, isize::from(on));
        }
        if let Some(ui) = super::ui() {
            if tag == INSIDE_TAG {
                stats_items::place_again(ui);
            } else {
                stats_items::sync(ui);
            }
        }
    }
    if tag == STATS_TAG && shown.stats_on {
        timer_tick(target, cmd, NIL); // Show readings without a wait.
    } else {
        redraw();
    }
}

unsafe fn tagged(
    menu: Id,
    title: &std::ffi::CStr,
    action: &std::ffi::CStr,
    tag: isize,
    target: Id,
) -> Id {
    unsafe {
        let item = add_item(menu, title, action, c"", target);
        send!(item,c"setTag:"=>(),tag=>isize);
        item
    }
}

unsafe fn submenu(menu: Id, title: &std::ffi::CStr, target: Id) -> Id {
    unsafe {
        let item = add_item(menu, title, c"systemAwake:", c"", target);
        let sub = send!(class(c"NSMenu"),c"new"=>Id);
        send!(sub,c"setAutoenablesItems:"=>(),flag(false)=>ObjcBool);
        send!(item,c"setSubmenu:"=>(),sub=>Id);
        send!(sub,c"release"=>());
        sub
    }
}

pub(super) unsafe fn install(menu: Id, target: Id) {
    unsafe {
        let stats = submenu(menu, c"System Stats", target);
        let choices = [
            (c"Show System Stats", STATS_TAG),
            (c"CPU", MODULE_TAG),
            (c"GPU", MODULE_TAG + 1),
            (c"RAM", MODULE_TAG + 2),
            (c"Disk", MODULE_TAG + 3),
            (c"Network", MODULE_TAG + 4),
            (c"Battery", MODULE_TAG + 5),
            (c"Show Graphs", GRAPHS_TAG),
            (c"Hide with Other Icons", INSIDE_TAG),
        ]
        .map(|(title, tag)| tagged(stats, title, c"moduleChoice:", tag, target));

        let awake = submenu(menu, c"Keep Awake", target);
        let awake_menu = send!(menu, c"itemWithTitle:" => Id, text(c"Keep Awake") => Id);
        let status = add_item(awake, c"Your Mac can sleep as usual.", c"systemAwake:", c"", target);
        send!(status,c"setEnabled:"=>(),flag(false)=>ObjcBool);
        for (label, base) in [(c"Keep Mac Awake", 610), (c"Keep Mac and Display Awake", 620)] {
            let sub = submenu(awake, label, target);
            for (i, choice) in [
                c"1 minute",
                c"15 minutes",
                c"30 minutes",
                c"1 hour",
                c"Until I Stop It",
            ]
            .into_iter()
            .enumerate()
            {
                tagged(sub, choice, c"systemAwake:", base + i as isize, target);
            }
        }
        let stop = tagged(awake, c"Stop", c"systemAwake:", 600, target);
        let owned = start_timer(SAMPLE_SECONDS, target, c"systemTick:", true);
        if owned.is_null() {
            // No Keep Awake without the battery safety poll.
            set_title(status, "Keep Awake could not start");
            return;
        }
        send!(owned, c"setTolerance:" => (), 0.2_f64 => f64);
        let old = preference(OLD_READOUT_KEY, 0);
        SYSTEM.with(|s| {
            *s.borrow_mut() = Some(Panel {
                host: Host::new(),
                network: Network::default(),
                processes: Processes::default(),
                snapshot: Snapshot::default(),
                cpu_history: History::default(),
                gpu_history: History::default(),
                ram_history: History::default(),
                read_history: History::default(),
                write_history: History::default(),
                down_history: History::default(),
                up_history: History::default(),
                net_total: (0, 0),
                top_cpu: Vec::new(),
                top_memory: Vec::new(),
                shown: Shown {
                    modules: preference(MODULES_KEY, migrate_readout(old)),
                    graphs: preference(GRAPHS_KEY, 1) != 0,
                    inside: preference(INSIDE_KEY, 1) != 0,
                    stats_on: preference(STATS_KEY, 1) != 0,
                    awake_on: preference(AWAKE_KEY, 0) != 0,
                },
                disk_bytes: None,
                sampled: None,
                choices,
                awake_menu,
                awake_status: status,
                awake_stop: stop,
                awake: None,
                notice: None,
                samples: 0,
                timer: owned,
            })
        });
        timer_tick(target, selector(c"systemTick:"), owned);
    }
}

pub(super) fn shutdown() {
    let state = SYSTEM.with(|s| s.borrow_mut().take());
    if let Some(mut p) = state {
        let _ = release(&mut p);
        if !p.timer.is_null() {
            unsafe {
                send!(p.timer,c"invalidate"=>());
                send!(p.timer,c"release"=>());
            }
        }
    }
}
