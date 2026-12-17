//! Today's totals from the activity file that Hysn Internal keeps on this Mac.
//! Only times, scores and app names are read; titles and addresses are skipped.

/// One stretch of time as Hysn records it.
#[derive(Debug, Clone, PartialEq)]
struct Span {
    start: i64,
    seconds: i64,
    kind: Kind,
    score: Option<f64>,
    app: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Active,
    Idle,
    Away,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Today {
    pub work_seconds: i64,
    pub break_seconds: i64,
    /// Average activity score, 0 to 100, weighted by time.
    pub score: Option<f64>,
    /// Active time as a share of the time from first to last activity.
    pub active_share: Option<f64>,
    pub first: Option<i64>,
    pub last: Option<i64>,
    /// The apps with the most active time, longest first.
    pub apps: Vec<(String, i64)>,
}

/// Adds up the spans that start in [day_start, day_start + 1 day). Each text is
/// one activity file; a span found in two files is counted once.
pub fn today(files: &[&str], day_start: i64) -> Today {
    const DAY: i64 = 86_400;
    const TOP: usize = 5;
    let mut spans: Vec<Span> = files
        .iter()
        .flat_map(|text| text.lines())
        .flat_map(spans_in_line)
        .filter(|s| s.start >= day_start && s.start < day_start + DAY && s.seconds > 0)
        .collect();
    spans.sort_by_key(|s| s.start);
    spans.dedup_by(|a, b| a.start == b.start && a.kind == b.kind && a.app == b.app);

    let active: Vec<&Span> = spans.iter().filter(|s| s.kind == Kind::Active).collect();
    let (Some(first), Some(last)) = (active.first(), active.last()) else {
        return Today::default();
    };
    let (first, last) = (first.start, last.start + last.seconds);
    let work: i64 = active.iter().map(|s| s.seconds).sum();
    // Only pauses during the working day are breaks, not the night before.
    let breaks: i64 = spans
        .iter()
        .filter(|s| s.kind != Kind::Active && s.start >= first && s.start < last)
        .map(|s| s.seconds.min(last - s.start))
        .sum();
    let scored: Vec<(f64, i64)> = active
        .iter()
        .filter_map(|s| Some((s.score?, s.seconds)))
        .collect();
    let scored_time: i64 = scored.iter().map(|(_, t)| t).sum();
    let mut apps: Vec<(String, i64)> = Vec::new();
    for s in &active {
        if s.app.is_empty() || s.app.starts_with('[') {
            continue; // Unnamed, or Hysn's own notes such as "[Agent offline]".
        }
        match apps.iter_mut().find(|(name, _)| *name == s.app) {
            Some((_, total)) => *total += s.seconds,
            None => apps.push((s.app.clone(), s.seconds)),
        }
    }
    apps.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    apps.truncate(TOP);
    let tracked = work + breaks;
    Today {
        work_seconds: work,
        break_seconds: breaks,
        score: (scored_time > 0).then(|| {
            scored.iter().map(|(score, t)| score * *t as f64).sum::<f64>() / scored_time as f64
        }),
        active_share: (tracked > 0).then(|| work as f64 / tracked as f64),
        first: Some(first),
        last: Some(last),
        apps,
    }
}

fn spans_in_line(line: &str) -> Vec<Span> {
    // Day files hold a list per line; Hysn's pending file holds one record.
    let items = match Parser::new(line).value() {
        Some(Json::List(items)) => items,
        Some(record @ Json::Object(_)) => vec![record],
        _ => return Vec::new(),
    };
    items
        .iter()
        .filter_map(|item| {
            let kind = match item.text("activity_type")? {
                "active" => Kind::Active,
                "idle" => Kind::Idle,
                "away" => Kind::Away,
                _ => return None,
            };
            Some(Span {
                start: epoch(item.text("started_at")?)?,
                seconds: item.number("duration_seconds")? as i64,
                kind,
                score: item.number("activity_score").map(|s| s.clamp(0.0, 100.0)),
                app: item.text("app_name").unwrap_or_default().trim().to_owned(),
            })
        })
        .collect()
}

/// Seconds since 1970 for a time like 2026-12-16T14:36:16.067000+00:00.
fn epoch(stamp: &str) -> Option<i64> {
    let b = stamp.as_bytes();
    let num = |from: usize, len: usize| -> Option<i64> {
        let part = stamp.get(from..from + len)?;
        part.bytes().all(|c| c.is_ascii_digit()).then(|| part.parse().ok())?
    };
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let (y, m, d) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
    let (h, min, s) = (num(11, 2)?, num(14, 2)?, num(17, 2)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || h > 23 || min > 59 || s > 60 {
        return None;
    }
    // Days from 1970-01-01 to the date (Howard Hinnant's civil-days method).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    // The offset follows the seconds and any fraction: Z, +hh:mm or -hh:mm.
    let rest = &stamp[19..];
    let zone = rest.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let offset = match zone.as_bytes().first() {
        None | Some(b'Z') => 0,
        Some(&sign @ (b'+' | b'-')) => {
            let hours: i64 = zone.get(1..3)?.parse().ok()?;
            let minutes: i64 = zone.get(4..6).unwrap_or("00").parse().ok()?;
            let total = hours * 3600 + minutes * 60;
            if sign == b'+' {
                total
            } else {
                -total
            }
        }
        _ => return None,
    };
    Some(days * 86_400 + h * 3600 + min * 60 + s - offset)
}

/// Enough JSON for Hysn's records. Strings keep their escapes decoded.
#[derive(Debug, Clone, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
}
impl Json {
    fn field(&self, name: &str) -> Option<&Json> {
        match self {
            Json::Object(fields) => fields.iter().find(|(k, _)| k == name).map(|(_, v)| v),
            _ => None,
        }
    }
    fn text(&self, name: &str) -> Option<&str> {
        match self.field(name)? {
            Json::Text(t) => Some(t),
            _ => None,
        }
    }
    fn number(&self, name: &str) -> Option<f64> {
        match self.field(name)? {
            Json::Number(n) if n.is_finite() => Some(*n),
            _ => None,
        }
    }
}

struct Parser<'a> {
    text: &'a [u8],
    at: usize,
    depth: usize,
}
impl<'a> Parser<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text: text.as_bytes(),
            at: 0,
            depth: 0,
        }
    }
    fn space(&mut self) {
        while self.text.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }
    fn eat(&mut self, c: u8) -> bool {
        self.space();
        let found = self.text.get(self.at) == Some(&c);
        self.at += usize::from(found);
        found
    }
    fn value(&mut self) -> Option<Json> {
        const DEEPEST: usize = 32;
        self.space();
        if self.depth > DEEPEST {
            return None;
        }
        match *self.text.get(self.at)? {
            b'[' => {
                self.at += 1;
                self.depth += 1;
                let mut items = Vec::new();
                if !self.eat(b']') {
                    loop {
                        items.push(self.value()?);
                        if self.eat(b']') {
                            break;
                        }
                        if !self.eat(b',') {
                            return None;
                        }
                    }
                }
                self.depth -= 1;
                Some(Json::List(items))
            }
            b'{' => {
                self.at += 1;
                self.depth += 1;
                let mut fields = Vec::new();
                if !self.eat(b'}') {
                    loop {
                        self.space();
                        let Json::Text(key) = self.value()? else {
                            return None;
                        };
                        if !self.eat(b':') {
                            return None;
                        }
                        fields.push((key, self.value()?));
                        if self.eat(b'}') {
                            break;
                        }
                        if !self.eat(b',') {
                            return None;
                        }
                    }
                }
                self.depth -= 1;
                Some(Json::Object(fields))
            }
            b'"' => self.string().map(Json::Text),
            b't' => self.word(b"true", Json::Bool(true)),
            b'f' => self.word(b"false", Json::Bool(false)),
            b'n' => self.word(b"null", Json::Null),
            _ => self.number(),
        }
    }
    fn word(&mut self, word: &[u8], value: Json) -> Option<Json> {
        let found = self.text.get(self.at..self.at + word.len())? == word;
        self.at += word.len();
        found.then_some(value)
    }
    fn number(&mut self) -> Option<Json> {
        let start = self.at;
        while self
            .text
            .get(self.at)
            .is_some_and(|c| c.is_ascii_digit() || b"+-.eE".contains(c))
        {
            self.at += 1;
        }
        let digits = std::str::from_utf8(&self.text[start..self.at]).ok()?;
        digits.parse().ok().map(Json::Number)
    }
    fn string(&mut self) -> Option<String> {
        self.at += 1; // The opening quote.
        let mut out = Vec::new();
        loop {
            let c = *self.text.get(self.at)?;
            self.at += 1;
            match c {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let escaped = *self.text.get(self.at)?;
                    self.at += 1;
                    match escaped {
                        b'n' => out.push(b'\n'),
                        b't' => out.push(b'\t'),
                        b'r' => out.push(b'\r'),
                        b'b' | b'f' => out.push(b' '),
                        b'u' => {
                            let hex = std::str::from_utf8(self.text.get(self.at..self.at + 4)?).ok()?;
                            self.at += 4;
                            let unit = u32::from_str_radix(hex, 16).ok()?;
                            // Surrogate pairs only appear in titles, which are not used.
                            let c = char::from_u32(unit).unwrap_or('\u{fffd}');
                            out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
                        }
                        other => out.push(other),
                    }
                }
                other => out.push(other),
            }
        }
    }
}

/// The file name date, YYYY-MM-DD, for a count of days since 1970.
pub fn date_of(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// "6 h 12 min", "45 min" or "0 min".
pub fn duration(seconds: i64) -> String {
    let minutes = seconds.max(0) / 60;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 1_797_465_600; // 2026-12-17 00:00 UTC

    fn span(start: &str, seconds: i64, kind: &str, score: i64, app: &str) -> String {
        format!(
            r#"{{"started_at":"{start}","duration_seconds":{seconds},"activity_type":"{kind}","activity_score":{score},"app_name":"{app}","window_title":"Secret \"plan\" \u00e9","url":"https://x"}}"#
        )
    }

    #[test]
    fn times_with_any_offset_become_the_same_moment() {
        assert_eq!(epoch("2026-12-17T00:00:00Z"), Some(DAY));
        assert_eq!(epoch("2026-12-17T00:00:00.067000+00:00"), Some(DAY));
        assert_eq!(epoch("2026-12-17T05:30:00+05:30"), Some(DAY));
        assert_eq!(epoch("2026-12-16T19:00:00-05:00"), Some(DAY));
        assert_eq!(epoch("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(epoch("2024-03-01T00:00:00Z"), Some(1_709_251_200));
        for bad in ["", "2026-13-01T00:00:00Z", "2026-12-17 junk", "2026-12-17T00:00:00?"] {
            assert_eq!(epoch(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_day_adds_up_work_breaks_score_and_apps() {
        let line1 = format!(
            "[{},{}]",
            span("2026-12-16T22:00:00Z", 3600, "away", 0, ""), // Night before.
            span("2026-12-17T09:00:00Z", 3600, "active", 80, "Code"),
        );
        let line2 = format!(
            "[{},{},{}]",
            span("2026-12-17T10:00:00Z", 1800, "away", 0, ""),
            span("2026-12-17T10:30:00Z", 1800, "active", 20, "Mail"),
            span("2026-12-17T11:00:00Z", 600, "active", 100, "[Agent offline]"),
        );
        // The pending file repeats the last record, one per line.
        let pending = span("2026-12-17T11:00:00Z", 600, "active", 100, "[Agent offline]");
        let text = format!("{line1}\n{line2}\nnot json\n{pending}\n");
        // The same file read twice must not count twice.
        let t = today(&[&text, &text], DAY);
        assert_eq!(t.work_seconds, 6000);
        assert_eq!(t.break_seconds, 1800);
        let score = t.score.unwrap();
        assert!((score - (80. * 3600. + 20. * 1800. + 100. * 600.) / 6000.).abs() < 1e-9);
        assert!((t.active_share.unwrap() - 6000. / 7800.).abs() < 1e-9);
        assert_eq!(t.apps, vec![("Code".into(), 3600), ("Mail".into(), 1800)]);
        assert_eq!(t.first, Some(DAY + 9 * 3600));
        assert_eq!(t.last, Some(DAY + 11 * 3600 + 600));
    }

    #[test]
    fn no_activity_today_means_no_numbers() {
        let text = format!("[{}]", span("2026-12-16T09:00:00Z", 60, "active", 50, "Code"));
        assert_eq!(today(&[&text], DAY), Today::default());
        assert_eq!(today(&["", "[", "{\"a\":"], DAY), Today::default());
    }

    #[test]
    fn deep_or_broken_json_is_refused() {
        assert_eq!(Parser::new(&"[".repeat(100)).value(), None);
        assert_eq!(Parser::new("[1,]").value(), None);
        assert_eq!(Parser::new(r#""a\u00e9\"b""#).value(), Some(Json::Text("a\u{e9}\"b".into())));
    }

    #[test]
    fn file_dates_match_the_calendar() {
        assert_eq!(date_of(0), "1970-01-01");
        assert_eq!(date_of(DAY / 86_400), "2026-12-17");
        assert_eq!(date_of(1_709_251_200 / 86_400 - 1), "2024-02-29");
    }

    #[test]
    fn durations_read_naturally() {
        assert_eq!(duration(0), "0 min");
        assert_eq!(duration(59), "0 min");
        assert_eq!(duration(45 * 60), "45 min");
        assert_eq!(duration(2 * 3600), "2 h");
        assert_eq!(duration(6 * 3600 + 12 * 60 + 5), "6 h 12 min");
    }
}
