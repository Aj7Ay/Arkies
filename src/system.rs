//! Platform-independent calculations and user-selected power policy.
pub const LOW_BATTERY_PERCENT: u8 = 15;

use std::collections::VecDeque;

/// Shares of the last sampling interval, each 0 to 100.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CpuLoad {
    pub user: f64,
    pub system: f64,
    pub idle: f64,
}
impl CpuLoad {
    pub fn busy(self) -> f64 {
        self.user + self.system
    }
}

pub fn cpu_load(previous: [u32; 4], current: [u32; 4]) -> Option<CpuLoad> {
    // Darwin order: user, system, idle, nice. Kernel tick counters can wrap.
    let delta = std::array::from_fn::<_, 4, _>(|i| u64::from(current[i].wrapping_sub(previous[i])));
    if delta.iter().any(|&n| n > i32::MAX as u64) {
        return None; // Discontinuity, not an ordinary single wrap.
    }
    let total: u64 = delta.iter().sum();
    if total == 0 {
        return None;
    }
    let share = |n: u64| n as f64 * 100.0 / total as f64;
    Some(CpuLoad {
        user: share(delta[0] + delta[3]),
        system: share(delta[1]),
        idle: share(delta[2]),
    })
}

/// Bytes moved between two 32-bit interface counters. A large jump is a
/// counter reset, so it counts as no traffic.
pub fn counter_delta(previous: u32, current: u32) -> u64 {
    let delta = current.wrapping_sub(previous);
    if delta > i32::MAX as u32 {
        0
    } else {
        u64::from(delta)
    }
}

pub fn percent(part: u64, total: u64) -> Option<u8> {
    if total == 0 || part > total {
        return None;
    }
    Some(((u128::from(part) * 100 + u128::from(total) / 2) / u128::from(total)) as u8)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ram {
    pub app: u64,
    pub wired: u64,
    pub compressed: u64,
    pub total: u64,
}
impl Ram {
    // Approximate Activity Monitor-style used RAM (anonymous + wired +
    // compressor, minus purgeable pages). Not a memory-pressure metric.
    pub fn from_pages(
        anonymous: u32,
        wired: u32,
        compressed: u32,
        purgeable: u32,
        page_size: u64,
        total: u64,
    ) -> Option<Self> {
        if page_size == 0 || total == 0 {
            return None;
        }
        let bytes = |pages: u32| u64::from(pages).checked_mul(page_size);
        let ram = Self {
            app: bytes(anonymous.saturating_sub(purgeable))?,
            wired: bytes(wired)?,
            compressed: bytes(compressed)?,
            total,
        };
        (ram.used() <= total).then_some(ram)
    }
    pub fn used(self) -> u64 {
        self.app
            .saturating_add(self.wired)
            .saturating_add(self.compressed)
    }
}

pub const HISTORY_SAMPLES: usize = 60;

/// Most recent samples, oldest first. Memory only.
#[derive(Debug, Clone, Default)]
pub struct History(VecDeque<f64>);
impl History {
    pub fn push(&mut self, value: Option<f64>) {
        let value = value.filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(0.0);
        if self.0.len() == HISTORY_SAMPLES {
            self.0.pop_front();
        }
        self.0.push_back(value);
    }
    pub fn last(&self, count: usize) -> impl ExactSizeIterator<Item = f64> + '_ {
        self.0
            .iter()
            .skip(self.0.len().saturating_sub(count))
            .copied()
    }
    pub fn peak(&self) -> f64 {
        self.0.iter().copied().fold(0.0, f64::max)
    }
}

/// One menu bar item per module. The order is also the left-to-right order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Module {
    Cpu,
    Gpu,
    Ram,
    Disk,
    Network,
    Battery,
}
impl Module {
    pub const ALL: [Self; 6] = [
        Self::Cpu,
        Self::Gpu,
        Self::Ram,
        Self::Disk,
        Self::Network,
        Self::Battery,
    ];
    /// CPU, RAM and network.
    pub const DEFAULT_MASK: isize = 0b01_0101;

    pub fn decode(id: isize) -> Option<Self> {
        Self::ALL.get(usize::try_from(id).ok()?).copied()
    }
    pub fn bit(self) -> isize {
        1 << self as isize
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::Gpu => "GPU",
            Self::Ram => "RAM",
            Self::Disk => "Disk",
            Self::Network => "Network",
            Self::Battery => "Battery",
        }
    }
}

/// Keeps the single readout chosen in 0.4 visible after the upgrade.
pub fn migrate_readout(old: isize) -> isize {
    Module::DEFAULT_MASK
        | match old {
            3 => Module::Battery.bit(),
            _ => 0,
        }
}

fn scaled(value: f64, step: f64, units: &[&str]) -> String {
    let mut value = value.max(0.0);
    let mut unit = 0;
    // 999.5 would round to a four-digit "1000", so move up a unit first.
    while value >= 999.5 && unit + 1 < units.len() {
        value /= step;
        unit += 1;
    }
    if unit > 0 && value < 9.95 {
        format!("{value:.1} {}", units[unit])
    } else {
        format!("{value:.0} {}", units[unit])
    }
}
pub fn format_rate(bytes_per_second: f64) -> String {
    scaled(
        bytes_per_second / 1000.0,
        1000.0,
        &["KB/s", "MB/s", "GB/s"],
    )
}
/// Decimal units, as Finder shows storage.
pub fn format_storage(bytes: u64) -> String {
    scaled(bytes as f64 / 1e6, 1000.0, &["MB", "GB", "TB"])
}
/// Binary units, as Activity Monitor shows memory.
pub fn format_memory(bytes: u64) -> String {
    let gb = bytes as f64 / 1_073_741_824.0;
    if gb >= 1.0 {
        format!("{gb:.1} GB")
    } else {
        format!("{:.0} MB", bytes as f64 / 1_048_576.0)
    }
}
pub fn format_time(s: u64) -> String {
    if s >= 86_400 {
        format!("{} d {} h", s / 86_400, (s % 86_400) / 3600)
    } else if s >= 3600 {
        format!("{} h {:02} min", s / 3600, (s % 3600) / 60)
    } else if s >= 60 {
        format!("{} min {:02} s", s / 60, s % 60)
    } else {
        format!("{s} s")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Power {
    Ac,
    Battery,
    Unknown,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub power: Power,
    pub charging: bool,
    /// To empty on battery, to full while charging; absent while estimating.
    pub minutes: Option<u64>,
}

pub fn low_battery(b: Option<Battery>) -> bool {
    b.is_some_and(|b| b.power == Power::Battery && b.percent <= LOW_BATTERY_PERCENT)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AwakeMode {
    Mac,
    Display,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AwakeDuration {
    Timed(u64),
    UntilOff,
}

pub fn awake_choice(tag: isize) -> Option<(AwakeMode, AwakeDuration)> {
    let m = match tag {
        610..=614 => AwakeMode::Mac,
        620..=624 => AwakeMode::Display,
        _ => return None,
    };
    let d = match tag % 10 {
        0 => AwakeDuration::Timed(60),
        1 => AwakeDuration::Timed(900),
        2 => AwakeDuration::Timed(1800),
        3 => AwakeDuration::Timed(3600),
        _ => AwakeDuration::UntilOff,
    };
    Some((m, d))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn busy(previous: [u32; 4], current: [u32; 4]) -> Option<f64> {
        cpu_load(previous, current).map(CpuLoad::busy)
    }

    #[test]
    fn only_cpu_idle_is_excluded() {
        assert_eq!(busy([10, 20, 100, 5], [20, 30, 130, 15]), Some(50.0));
        assert_eq!(busy([10, 20, 100, 5], [10, 20, 100, 5]), None);
        assert_eq!(busy([10, 20, 100, 5], [0, 0, 0, 0]), None);
    }

    #[test]
    fn cpu_wrap_is_supported() {
        assert_eq!(busy([u32::MAX - 1, 0, 0, 0], [1, 0, 3, 0]), Some(50.0));
    }

    #[test]
    fn network_counters_wrap_but_a_reset_is_not_traffic() {
        assert_eq!(counter_delta(100, 350), 250);
        assert_eq!(counter_delta(u32::MAX - 9, 10), 20);
        assert_eq!(counter_delta(5_000_000, 0), 0);
    }

    #[test]
    fn percentages_reject_invalid_measurements() {
        assert_eq!(percent(1, 0), None);
        assert_eq!(percent(11, 10), None);
        assert_eq!(percent(u64::MAX, u64::MAX), Some(100));
    }

    #[test]
    fn ram_formula_and_bounds() {
        let ram = Ram::from_pages(20, 10, 5, 5, 4096, 1_000_000).unwrap();
        assert_eq!(ram.used(), 122_880);
        assert_eq!(ram.app, 61_440);
        assert_eq!(Ram::from_pages(20, 10, 5, 5, 4096, 1000), None);
        assert_eq!(Ram::from_pages(20, 10, 5, 5, 0, 1000), None);
    }

    #[test]
    fn history_is_bounded_and_keeps_the_newest_samples() {
        let mut h = History::default();
        for n in 0..HISTORY_SAMPLES + 5 {
            h.push(Some(n as f64));
        }
        assert_eq!(h.last(1000).len(), HISTORY_SAMPLES);
        assert_eq!(h.last(2).collect::<Vec<_>>(), [63.0, 64.0]);
        h.push(None);
        h.push(Some(f64::NAN));
        assert_eq!(h.last(2).collect::<Vec<_>>(), [0.0, 0.0]);
        assert_eq!(h.peak(), 64.0);
    }

    #[test]
    fn modules_round_trip_and_upgrades_keep_the_battery_readout() {
        for (i, m) in Module::ALL.into_iter().enumerate() {
            assert_eq!(Module::decode(i as isize), Some(m));
        }
        assert_eq!(Module::decode(6), None);
        assert_eq!(Module::decode(-1), None);
        assert_ne!(migrate_readout(3) & Module::Battery.bit(), 0);
        assert_eq!(migrate_readout(0), Module::DEFAULT_MASK);
    }

    #[test]
    fn values_stay_short_enough_for_the_menu_bar() {
        assert_eq!(format_rate(0.0), "0 KB/s");
        assert_eq!(format_rate(12_400.0), "12 KB/s");
        assert_eq!(format_rate(999_600.0), "1.0 MB/s");
        assert_eq!(format_rate(45_000_000.0), "45 MB/s");
        assert_eq!(format_storage(494_000_000_000), "494 GB");
        assert_eq!(format_memory(512 * 1_048_576), "512 MB");
        assert_eq!(format_memory(3 * 1_073_741_824 / 2), "1.5 GB");
        assert_eq!(format_time(90_000), "1 d 1 h");
        assert_eq!(format_time(60), "1 min 00 s");
        assert_eq!(format_time(59), "59 s");
    }

    #[test]
    fn only_known_discharging_battery_triggers_cutoff() {
        let low = |percent, power| {
            low_battery(Some(Battery {
                percent,
                power,
                charging: false,
                minutes: None,
            }))
        };
        assert!(low(15, Power::Battery));
        assert!(!low(16, Power::Battery));
        assert!(!low(0, Power::Ac));
        assert!(!low(0, Power::Unknown));
        assert!(!low_battery(None));
    }

    #[test]
    fn only_explicit_awake_actions_start_a_session() {
        assert_eq!(
            awake_choice(611),
            Some((AwakeMode::Mac, AwakeDuration::Timed(900)))
        );
        assert_eq!(
            awake_choice(624),
            Some((AwakeMode::Display, AwakeDuration::UntilOff))
        );
        assert_eq!(awake_choice(600), None);
        assert_eq!(awake_choice(615), None);
    }
}
