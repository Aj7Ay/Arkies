//! Layout state only. Native callbacks and Apple APIs live in macos.rs.
pub mod appearance;
pub mod system;
pub mod worktime;

/// While icons show, the divider takes one point; see remove_padding in macos.rs.
pub const DIVIDER_WIDTH: f64 = 0.0;
/// Wide enough to push every item left of the divider off any display.
pub const OVERFLOW_WIDTH: f64 = 10_000.0;
pub const DEFAULT_REHIDE_SECONDS: isize = 15;
pub const REHIDE_CHOICES: [isize; 5] = [0, 5, 15, 30, 60];

/// Only offered delays are accepted from saved preferences.
pub fn rehide_seconds(saved: isize) -> isize {
    if REHIDE_CHOICES.contains(&saved) {
        saved
    } else {
        DEFAULT_REHIDE_SECONDS
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Layout {
    /// Shown until the user hides the icons again.
    #[default]
    Visible,
    Hidden,
    /// Shown for now; the icons go back inside when the timer ends.
    Peek,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Peek,
    Expired,
    Show,
    Hide,
}

#[derive(Debug, Default)]
pub struct Controller {
    layout: Layout,
}

impl Controller {
    pub fn layout(&self) -> Layout {
        self.layout
    }

    pub fn is_tucked(&self) -> bool {
        self.layout == Layout::Hidden
    }

    pub fn divider_width(&self) -> f64 {
        if self.is_tucked() {
            OVERFLOW_WIDTH
        } else {
            DIVIDER_WIDTH
        }
    }

    pub fn dispatch(&mut self, event: Event) {
        self.layout = match (event, self.layout) {
            (Event::Show, _) => Layout::Visible,
            (Event::Hide, _) => Layout::Hidden,
            (Event::Peek, Layout::Hidden) => Layout::Peek,
            (Event::Expired, Layout::Peek) => Layout::Hidden,
            (_, unchanged) => unchanged,
        };
    }
}

/// Notices when an icon leaves the menu bar while the user moves icons.
#[derive(Debug, Clone, Copy, Default)]
pub struct IconCount {
    most: Option<usize>,
    last: Option<usize>,
}

impl IconCount {
    /// Takes the number of icons now; returns whether one is missing. macOS can
    /// briefly show an icon twice, so only a repeated count raises the total.
    pub fn is_missing(&mut self, now: usize) -> bool {
        if self.last == Some(now) && self.most.is_none_or(|most| now > most) {
            self.most = Some(now);
        }
        self.last = Some(now);
        self.most.is_some_and(|most| now < most)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(events: &[Event]) -> Controller {
        let mut c = Controller::default();
        for &e in events {
            c.dispatch(e);
        }
        c
    }

    #[test]
    fn hide_expands_the_divider_and_show_restores_it() {
        assert_eq!(after(&[]).divider_width(), DIVIDER_WIDTH);
        assert_eq!(after(&[Event::Hide]).divider_width(), OVERFLOW_WIDTH);
        assert_eq!(
            after(&[Event::Hide, Event::Show]).divider_width(),
            DIVIDER_WIDTH
        );
    }

    #[test]
    fn peek_goes_back_inside_when_the_timer_ends() {
        let c = after(&[Event::Hide, Event::Peek]);
        assert_eq!(c.layout(), Layout::Peek);
        assert_eq!(c.divider_width(), DIVIDER_WIDTH);
        assert!(after(&[Event::Hide, Event::Peek, Event::Expired]).is_tucked());
    }

    #[test]
    fn a_stale_timer_does_not_hide_icons_the_user_chose_to_show() {
        let c = after(&[Event::Hide, Event::Peek, Event::Show, Event::Expired]);
        assert_eq!(c.layout(), Layout::Visible);
    }

    #[test]
    fn peek_only_applies_to_hidden_icons() {
        assert_eq!(after(&[Event::Peek]).layout(), Layout::Visible);
    }

    #[test]
    fn unknown_rehide_delays_use_the_default() {
        assert_eq!(rehide_seconds(0), 0);
        assert_eq!(rehide_seconds(60), 60);
        assert_eq!(rehide_seconds(7), DEFAULT_REHIDE_SECONDS);
        assert_eq!(rehide_seconds(-1), DEFAULT_REHIDE_SECONDS);
    }

    #[test]
    fn a_removed_icon_is_noticed_until_it_returns() {
        let mut count = IconCount::default();
        let seen = [9, 9, 10, 9, 8, 8, 9].map(|n| count.is_missing(n));
        assert_eq!(seen, [false, false, false, false, true, true, false]);
    }
}
