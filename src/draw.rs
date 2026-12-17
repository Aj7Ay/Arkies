//! Small drawing helpers for the stats images and panels. Top-left origin.
#![deny(unsafe_op_in_unsafe_fn)]
use super::{class, objc_msgSend, selector, text, Id, Point, Rect, Sel, Size};
use arkies::system::History;
use std::ffi::CString;

#[link(name = "AppKit", kind = "framework")]
extern "C" {
    static NSFontAttributeName: Id;
    static NSForegroundColorAttributeName: Id;
}

pub const REGULAR: f64 = 0.0;
pub const MEDIUM: f64 = 0.23;
pub const SEMIBOLD: f64 = 0.3;
pub const BOLD: f64 = 0.4;

pub fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        origin: Point { x, y },
        size: Size { width, height },
    }
}

#[derive(Clone, Copy)]
pub enum Color {
    /// The text color of the current appearance at this opacity.
    Ink(f64),
    /// A fixed color, the same in light and dark, with an opacity.
    Rgb(u32, f64),
    Blue,
    Orange,
    Aqua,
    Yellow,
    Green,
    Violet,
    Red,
}

#[derive(Clone, Copy)]
pub struct Canvas {
    pub dark: bool,
    /// False measures a layout without drawing it.
    pub live: bool,
}

impl Canvas {
    pub unsafe fn color(self, color: Color, opacity: f64) -> Id {
        // Light and dark steps are chosen separately for color-vision safety.
        let (rgb, alpha) = match (color, self.dark) {
            (Color::Rgb(rgb, a), _) => (rgb, a),
            (Color::Ink(a), false) => (0x000000, a),
            (Color::Ink(a), true) => (0xffffff, a),
            (Color::Blue, false) => (0x257de0, 1.0),
            (Color::Blue, true) => (0x338ced, 1.0),
            (Color::Orange, false) => (0xf47230, 1.0),
            (Color::Orange, true) => (0xe76624, 1.0),
            (Color::Aqua, false) => (0x00b894, 1.0),
            (Color::Aqua, true) => (0x00a888, 1.0),
            (Color::Yellow, false) => (0xf2a600, 1.0),
            (Color::Yellow, true) => (0xd28e05, 1.0),
            (Color::Green, false) => (0x008a17, 1.0),
            (Color::Green, true) => (0x0aac23, 1.0),
            (Color::Violet, false) => (0x6a4ce2, 1.0),
            (Color::Violet, true) => (0x9887ef, 1.0),
            (Color::Red, false) => (0xec4647, 1.0),
            (Color::Red, true) => (0xeb6263, 1.0),
        };
        let part = |shift: u32| f64::from((rgb >> shift) & 0xff_u32) / 255.0;
        unsafe {
            send!(class(c"NSColor"), c"colorWithSRGBRed:green:blue:alpha:" => Id,
                part(16) => f64, part(8) => f64, part(0) => f64, alpha * opacity => f64)
        }
    }

    pub fn fill(self, area: Rect, radius: f64, color: Color) {
        if !self.live || area.size.width <= 0.0 || area.size.height <= 0.0 {
            return;
        }
        let radius = radius
            .min(area.size.width / 2.0)
            .min(area.size.height / 2.0);
        unsafe {
            send!(self.color(color, 1.0), c"setFill" => ());
            let path = send!(class(c"NSBezierPath"),
                c"bezierPathWithRoundedRect:xRadius:yRadius:" => Id,
                area => Rect, radius => f64, radius => f64);
            send!(path, c"fill" => ());
        }
    }

    unsafe fn styled(size: f64, weight: f64, color: Id) -> Id {
        unsafe {
            let font = send!(class(c"NSFont"), c"monospacedDigitSystemFontOfSize:weight:" => Id,
                size => f64, weight => f64);
            let style = send!(class(c"NSMutableDictionary"), c"dictionary" => Id);
            send!(style, c"setObject:forKey:" => (), font => Id, NSFontAttributeName => Id);
            send!(style, c"setObject:forKey:" => (), color => Id, NSForegroundColorAttributeName => Id);
            style
        }
    }

    /// How wide the text is drawn.
    pub fn width(self, value: &str, font: (f64, f64)) -> f64 {
        let Ok(value) = CString::new(value) else {
            return 0.0;
        };
        unsafe {
            let style = Self::styled(font.0, font.1, self.color(Color::Ink(1.0), 1.0));
            send!(text(&value), c"sizeWithAttributes:" => Size, style => Id).width
        }
    }
    pub fn text(self, at: (f64, f64), value: &str, font: (f64, f64), color: Color) {
        self.place(at, value, font, color, 0.0);
    }
    /// `at.0` is the right edge of the text.
    pub fn text_right(self, at: (f64, f64), value: &str, font: (f64, f64), color: Color) {
        self.place(at, value, font, color, 1.0);
    }
    /// `at.0` is the middle of the text.
    pub fn text_center(self, at: (f64, f64), value: &str, font: (f64, f64), color: Color) {
        self.place(at, value, font, color, 0.5);
    }
    fn place(self, (x, y): (f64, f64), value: &str, font: (f64, f64), color: Color, shift: f64) {
        let Ok(value) = CString::new(value) else {
            return;
        };
        if !self.live {
            return;
        }
        unsafe {
            let value = text(&value);
            let style = Self::styled(font.0, font.1, self.color(color, 1.0));
            let width = if shift > 0.0 {
                send!(value, c"sizeWithAttributes:" => Size, style => Id).width
            } else {
                0.0
            };
            send!(value, c"drawAtPoint:withAttributes:" => (),
                Point { x: x - width * shift, y } => Point, style => Id);
        }
    }

    pub fn outline(self, area: Rect, radius: f64, width: f64, color: Color) {
        if !self.live {
            return;
        }
        // Keep the whole stroke inside the area.
        let area = rect(
            area.origin.x + width / 2.0,
            area.origin.y + width / 2.0,
            area.size.width - width,
            area.size.height - width,
        );
        unsafe {
            send!(self.color(color, 1.0), c"setStroke" => ());
            let path = send!(class(c"NSBezierPath"),
                c"bezierPathWithRoundedRect:xRadius:yRadius:" => Id,
                area => Rect, radius => f64, radius => f64);
            send!(path, c"setLineWidth:" => (), width => f64);
            send!(path, c"stroke" => ());
        }
    }

    pub fn polygon(self, points: &[(f64, f64)], color: Color) {
        if !self.live || points.len() < 3 {
            return;
        }
        unsafe {
            send!(self.color(color, 1.0), c"setFill" => ());
            let path = send!(class(c"NSBezierPath"), c"bezierPath" => Id);
            for (i, &(x, y)) in points.iter().enumerate() {
                if i == 0 {
                    send!(path, c"moveToPoint:" => (), Point { x, y } => Point);
                } else {
                    send!(path, c"lineToPoint:" => (), Point { x, y } => Point);
                }
            }
            send!(path, c"closePath" => ());
            send!(path, c"fill" => ());
        }
    }

    /// The Arkies bat: the same original outline as the menu bar icon.
    pub fn bat(self, center: (f64, f64), width: f64, color: Color) {
        if !self.live {
            return;
        }
        let scale = width / 198.0;
        let at = |x: f64, y: f64| Point {
            x: center.0 + (x - 128.0) * scale,
            y: center.1 + (y - 128.0) * 1.18 * scale,
        };
        unsafe {
            send!(self.color(color, 1.0), c"setFill" => ());
            let path = send!(class(c"NSBezierPath"), c"bezierPath" => Id);
            let line = |x, y| send!(path, c"lineToPoint:" => (), at(x, y) => Point);
            let curve = |a: (f64, f64), b: (f64, f64), end: (f64, f64)| {
                send!(path, c"curveToPoint:controlPoint1:controlPoint2:" => (),
                    at(end.0, end.1) => Point, at(a.0, a.1) => Point, at(b.0, b.1) => Point)
            };
            send!(path, c"moveToPoint:" => (), at(128., 101.) => Point);
            line(120., 100.);
            line(112., 83.);
            line(108., 111.);
            curve((87., 120.), (74., 82.), (29., 78.));
            curve((43., 87.), (47., 104.), (50., 136.));
            curve((61., 127.), (76., 133.), (84., 151.));
            curve((99., 138.), (113., 153.), (128., 179.));
            curve((143., 153.), (157., 138.), (172., 151.));
            curve((180., 133.), (195., 127.), (206., 136.));
            curve((209., 104.), (213., 87.), (227., 78.));
            curve((182., 82.), (169., 120.), (148., 111.));
            line(144., 83.);
            line(136., 100.);
            send!(path, c"closePath" => ());
            send!(path, c"fill" => ());
        }
    }

    /// One line with a light wash below it. The newest sample is at the right.
    pub fn trend(self, area: Rect, history: &History, top: f64, color: Color) {
        let points = history.last(arkies::system::HISTORY_SAMPLES);
        if !self.live || points.len() < 2 || top <= 0.0 {
            return;
        }
        let step = area.size.width / (arkies::system::HISTORY_SAMPLES - 1) as f64;
        let bottom = area.origin.y + area.size.height;
        let first = area.origin.x + area.size.width - (points.len() - 1) as f64 * step;
        unsafe {
            let line = send!(class(c"NSBezierPath"), c"bezierPath" => Id);
            let wash = send!(class(c"NSBezierPath"), c"bezierPath" => Id);
            let mut last = first;
            for (i, value) in points.enumerate() {
                let point = || Point {
                    x: first + i as f64 * step,
                    y: bottom - (value / top).clamp(0.0, 1.0) * area.size.height,
                };
                last = point().x;
                if i == 0 {
                    send!(line, c"moveToPoint:" => (), point() => Point);
                    send!(wash, c"moveToPoint:" => (), Point { x: first, y: bottom } => Point);
                } else {
                    send!(line, c"lineToPoint:" => (), point() => Point);
                }
                send!(wash, c"lineToPoint:" => (), point() => Point);
            }
            send!(wash, c"lineToPoint:" => (), Point { x: last, y: bottom } => Point);
            send!(wash, c"closePath" => ());
            send!(self.color(color, 0.12), c"setFill" => ());
            send!(wash, c"fill" => ());
            send!(self.color(color, 1.0), c"setStroke" => ());
            send!(line, c"setLineWidth:" => (), 1.5_f64 => f64);
            send!(line, c"setLineJoinStyle:" => (), 1_usize => usize);
            send!(line, c"stroke" => ());
        }
    }
}
