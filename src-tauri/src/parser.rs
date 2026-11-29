use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveTime, TimeZone, Weekday};
use regex::Regex;

pub struct Parsed {
    pub task: String,
    pub due_at: i64,
    pub when: String,
}

const MONTH_NAMES: [&str; 12] = [
    "january", "february", "march", "april", "may", "june", "july", "august", "september",
    "october", "november", "december",
];

const MONTH_ALT: &str = "january|february|march|april|may|june|july|august|september|october|november|december|jan|feb|mar|apr|jun|jul|aug|sept|sep|oct|nov|dec";

fn take(work: &mut String, re: &Regex) -> Option<Vec<String>> {
    let (range, groups) = {
        let caps = re.captures(work.as_str())?;
        let range = caps.get(0)?.range();
        let groups: Vec<String> = (1..caps.len())
            .map(|i| caps.get(i).map(|m| m.as_str().to_string()).unwrap_or_default())
            .collect();
        (range, groups)
    };
    work.replace_range(range, " ");
    Some(groups)
}

fn month_number(word: &str) -> Option<u32> {
    let w = word.to_ascii_lowercase();
    if w == "sept" {
        return Some(9);
    }
    MONTH_NAMES
        .iter()
        .position(|m| *m == w || m[..3] == w)
        .map(|i| i as u32 + 1)
}

fn weekday_of(word: &str) -> Option<Weekday> {
    match word.to_ascii_lowercase().as_str() {
        "monday" => Some(Weekday::Mon),
        "tuesday" => Some(Weekday::Tue),
        "wednesday" => Some(Weekday::Wed),
        "thursday" => Some(Weekday::Thu),
        "friday" => Some(Weekday::Fri),
        "saturday" => Some(Weekday::Sat),
        "sunday" => Some(Weekday::Sun),
        _ => None,
    }
}

fn amount_of(word: &str) -> f64 {
    let w = word.to_ascii_lowercase();
    if w.starts_with("half") {
        return 0.5;
    }
    match w.as_str() {
        "a" | "an" | "one" => 1.0,
        "two" => 2.0,
        "three" => 3.0,
        "four" => 4.0,
        "five" => 5.0,
        "six" => 6.0,
        "seven" => 7.0,
        "eight" => 8.0,
        "nine" => 9.0,
        "ten" => 10.0,
        other => other.parse().unwrap_or(1.0),
    }
}

fn unit_seconds(word: &str) -> f64 {
    let w = word.to_ascii_lowercase();
    if w.starts_with("sec") {
        1.0
    } else if w.starts_with("min") {
        60.0
    } else if w.starts_with("hour") || w.starts_with("hr") {
        3600.0
    } else if w.starts_with("day") {
        86400.0
    } else {
        604800.0
    }
}

fn keyword_time(word: &str) -> Option<NaiveTime> {
    let hour = match word.to_ascii_lowercase().as_str() {
        "noon" => 12,
        "midnight" => 0,
        "morning" => 8,
        "afternoon" => 15,
        "evening" => 18,
        _ => 21,
    };
    NaiveTime::from_hms_opt(hour, 0, 0)
}

fn local(date: NaiveDate, time: NaiveTime) -> Result<DateTime<Local>, String> {
    Local
        .from_local_datetime(&date.and_time(time))
        .earliest()
        .ok_or_else(|| "That time does not exist on that day".to_string())
}

fn clean_task(raw: &str) -> String {
    let spaces = Regex::new(r"\s+").unwrap();
    let mut text = spaces.replace_all(raw, " ").trim().to_string();

    let lead = Regex::new(
        r"(?i)^(?:please\s+)?(?:remind\s+me|remember|reminder|set\s+a\s+reminder)\s*(?:to|that|about|of)?\s*",
    )
    .unwrap();
    text = lead.replace(&text, "").to_string();

    let lead_word = Regex::new(r"(?i)^(?:to|that|about|at|on|by|in|for|and)\s+").unwrap();
    text = lead_word.replace(&text, "").to_string();

    let tail_word = Regex::new(r"(?i)\s+(?:at|on|by|in|for|to)$").unwrap();
    text = tail_word.replace(&text, "").to_string();

    text.trim_matches(|c: char| c == '.' || c == ',' || c.is_whitespace())
        .to_string()
}

fn finish(work: &str, due: DateTime<Local>, now: DateTime<Local>) -> Result<Parsed, String> {
    let task = clean_task(work);
    if task.is_empty() {
        return Err("What should I remind you about".to_string());
    }
    let today = now.date_naive();
    let day = due.date_naive();
    let prefix = if day == today {
        "Today".to_string()
    } else if day == today + Duration::days(1) {
        "Tomorrow".to_string()
    } else {
        due.format("%a %d %b").to_string()
    };
    let when = format!("{}, {}", prefix, due.format("%I:%M %p"));
    Ok(Parsed {
        task,
        due_at: due.timestamp_millis(),
        when,
    })
}

pub fn parse(input: &str, now: DateTime<Local>) -> Result<Parsed, String> {
    let mut work = input.trim().to_string();
    if work.is_empty() {
        return Err("Say or type what to remind and when".to_string());
    }

    let relative = Regex::new(
        r"(?i)\bin\s+(\d+|an?|one|two|three|four|five|six|seven|eight|nine|ten|half\s+an?)\s*(seconds?|secs?|minutes?|mins?|hours?|hrs?|days?|weeks?)\b",
    )
    .unwrap();
    if let Some(g) = take(&mut work, &relative) {
        let seconds = amount_of(&g[0]) * unit_seconds(&g[1]);
        if seconds > 3_153_600_000.0 {
            return Err("That is too far away".to_string());
        }
        let due = now + Duration::seconds(seconds as i64);
        return finish(&work, due, now);
    }

    let day_first = Regex::new(&format!(
        r"(?i)\b(?:on\s+)?(\d{{1,2}})(?:st|nd|rd|th)?\s+(?:of\s+)?({})\b(?:,?\s+(\d{{4}}))?",
        MONTH_ALT
    ))
    .unwrap();
    let month_first = Regex::new(&format!(
        r"(?i)\b(?:on\s+)?({})\s+(\d{{1,2}})(?:st|nd|rd|th)?\b(?:,?\s+(\d{{4}}))?",
        MONTH_ALT
    ))
    .unwrap();

    let mut explicit: Option<(Option<i32>, u32, u32)> = None;
    if let Some(g) = take(&mut work, &day_first) {
        let month = month_number(&g[1]).ok_or("Unknown month".to_string())?;
        let day: u32 = g[0].parse().map_err(|_| "Bad day".to_string())?;
        explicit = Some((g[2].parse::<i32>().ok(), month, day));
    } else if let Some(g) = take(&mut work, &month_first) {
        let month = month_number(&g[0]).ok_or("Unknown month".to_string())?;
        let day: u32 = g[1].parse().map_err(|_| "Bad day".to_string())?;
        explicit = Some((g[2].parse::<i32>().ok(), month, day));
    }

    let mut offset: Option<i64> = None;
    let mut default_time: Option<NaiveTime> = None;
    let mut weekday: Option<(Weekday, bool)> = None;

    if explicit.is_none() {
        let after_tomorrow = Regex::new(r"(?i)\bday\s+after\s+tomorrow\b").unwrap();
        let tomorrow = Regex::new(r"(?i)\btomorrow\b").unwrap();
        let tonight = Regex::new(r"(?i)\btonight\b").unwrap();
        let today_word = Regex::new(r"(?i)\btoday\b").unwrap();
        let weekday_re = Regex::new(
            r"(?i)\b(?:(next|this|on)\s+)?(monday|tuesday|wednesday|thursday|friday|saturday|sunday)\b",
        )
        .unwrap();

        if take(&mut work, &after_tomorrow).is_some() {
            offset = Some(2);
        } else if take(&mut work, &tomorrow).is_some() {
            offset = Some(1);
        } else if take(&mut work, &tonight).is_some() {
            offset = Some(0);
            default_time = NaiveTime::from_hms_opt(20, 0, 0);
        } else if take(&mut work, &today_word).is_some() {
            offset = Some(0);
        } else if let Some(g) = take(&mut work, &weekday_re) {
            let day = weekday_of(&g[1]).ok_or("Unknown day".to_string())?;
            weekday = Some((day, g[0].eq_ignore_ascii_case("next")));
        }
    }

    let clock12 = Regex::new(
        r"(?i)\b(?:at\s+|by\s+)?(\d{1,2})(?:[:.\s]?(\d{2}))?\s*(am\b|pm\b|a\.m\.|p\.m\.)",
    )
    .unwrap();
    let clock24 = Regex::new(r"(?i)\b(?:(?:at|by)\s+)?(\d{1,2}):(\d{2})\b").unwrap();
    let keyword = Regex::new(
        r"(?i)\b(?:at\s+|in\s+the\s+|this\s+)?(noon|midnight|morning|afternoon|evening|night)\b",
    )
    .unwrap();

    let mut time: Option<NaiveTime> = None;
    if let Some(g) = take(&mut work, &clock12) {
        let hour: u32 = g[0].parse().map_err(|_| "Bad hour".to_string())?;
        let minute: u32 = if g[1].is_empty() {
            0
        } else {
            g[1].parse().map_err(|_| "Bad minute".to_string())?
        };
        let pm = g[2].to_ascii_lowercase().starts_with('p');
        if hour == 0 || hour > 12 || minute > 59 {
            return Err("That time does not look right".to_string());
        }
        let hour24 = match (hour, pm) {
            (12, false) => 0,
            (12, true) => 12,
            (h, true) => h + 12,
            (h, false) => h,
        };
        time = NaiveTime::from_hms_opt(hour24, minute, 0);
    } else if let Some(g) = take(&mut work, &clock24) {
        let hour: u32 = g[0].parse().map_err(|_| "Bad hour".to_string())?;
        let minute: u32 = g[1].parse().map_err(|_| "Bad minute".to_string())?;
        if hour > 23 || minute > 59 {
            return Err("That time does not look right".to_string());
        }
        time = NaiveTime::from_hms_opt(hour, minute, 0);
    } else if let Some(g) = take(&mut work, &keyword) {
        time = keyword_time(&g[0]);
    }

    if time.is_none() && default_time.is_none() {
        let bare = Regex::new(r"(?i)\b(?:at|by)\s+\d{1,2}\b").unwrap();
        if bare.is_match(&work) {
            return Err("Add am or pm, like at 5 pm".to_string());
        }
    }

    let has_date = explicit.is_some() || offset.is_some() || weekday.is_some();
    if !has_date && time.is_none() {
        return Err(
            "I could not find a time. Try: remind me tomorrow at 8 am to take my charger"
                .to_string(),
        );
    }

    let time = time
        .or(default_time)
        .or_else(|| NaiveTime::from_hms_opt(9, 0, 0))
        .ok_or("Bad time".to_string())?;

    let today = now.date_naive();
    let date = match (explicit, offset, weekday) {
        (Some((year, month, day)), _, _) => match year {
            Some(y) => NaiveDate::from_ymd_opt(y, month, day)
                .ok_or("That date does not exist".to_string())?,
            None => {
                let this_year = NaiveDate::from_ymd_opt(today.year(), month, day)
                    .ok_or("That date does not exist".to_string())?;
                if this_year < today {
                    NaiveDate::from_ymd_opt(today.year() + 1, month, day)
                        .ok_or("That date does not exist".to_string())?
                } else {
                    this_year
                }
            }
        },
        (None, Some(n), _) => today + Duration::days(n),
        (None, None, Some((day, next))) => {
            let ahead = (day.num_days_from_monday() as i64 + 7
                - today.weekday().num_days_from_monday() as i64)
                % 7;
            let ahead = if ahead == 0 && next { 7 } else { ahead };
            today + Duration::days(ahead)
        }
        (None, None, None) => today,
    };

    let mut due = local(date, time)?;
    if due <= now {
        if weekday.is_some() {
            due = local(date + Duration::days(7), time)?;
        } else if !has_date {
            due = local(date + Duration::days(1), time)?;
        } else {
            return Err("That time is already in the past".to_string());
        }
    }

    finish(&work, due, now)
}