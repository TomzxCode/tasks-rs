use chrono::{Datelike, Local, NaiveDate};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frequency {
    Minutely,
    Hourly,
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

impl Frequency {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_uppercase().as_str() {
            "MINUTELY" => Some(Self::Minutely),
            "HOURLY" => Some(Self::Hourly),
            "DAILY" => Some(Self::Daily),
            "WEEKLY" => Some(Self::Weekly),
            "MONTHLY" => Some(Self::Monthly),
            "YEARLY" => Some(Self::Yearly),
            _ => None,
        }
    }

    pub fn legacy(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "minutely" => Some(Self::Minutely),
            "hourly" => Some(Self::Hourly),
            "daily" => Some(Self::Daily),
            "weekly" => Some(Self::Weekly),
            "monthly" => Some(Self::Monthly),
            "yearly" => Some(Self::Yearly),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Minutely => "MINUTELY",
            Self::Hourly => "HOURLY",
            Self::Daily => "DAILY",
            Self::Weekly => "WEEKLY",
            Self::Monthly => "MONTHLY",
            Self::Yearly => "YEARLY",
        }
    }

    pub fn single_label(self) -> &'static str {
        match self {
            Self::Minutely => "minutely",
            Self::Hourly => "hourly",
            Self::Daily => "daily",
            Self::Weekly => "weekly",
            Self::Monthly => "monthly",
            Self::Yearly => "yearly",
        }
    }

    pub fn plural_unit(self, interval: i64) -> String {
        let unit = match self {
            Self::Minutely => "minute",
            Self::Hourly => "hour",
            Self::Daily => "day",
            Self::Weekly => "week",
            Self::Monthly => "month",
            Self::Yearly => "year",
        };
        if interval == 1 {
            format!("{interval} {unit}")
        } else {
            format!("{interval} {unit}s")
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weekday {
    Su,
    Mo,
    Tu,
    We,
    Th,
    Fr,
    Sa,
}

impl Weekday {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "SU" => Some(Self::Su),
            "MO" => Some(Self::Mo),
            "TU" => Some(Self::Tu),
            "WE" => Some(Self::We),
            "TH" => Some(Self::Th),
            "FR" => Some(Self::Fr),
            "SA" => Some(Self::Sa),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Su => "SU",
            Self::Mo => "MO",
            Self::Tu => "TU",
            Self::We => "WE",
            Self::Th => "TH",
            Self::Fr => "FR",
            Self::Sa => "SA",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Self::Su => "Sun",
            Self::Mo => "Mon",
            Self::Tu => "Tue",
            Self::We => "Wed",
            Self::Th => "Thu",
            Self::Fr => "Fri",
            Self::Sa => "Sat",
        }
    }

    pub fn long(self) -> &'static str {
        match self {
            Self::Su => "Sunday",
            Self::Mo => "Monday",
            Self::Tu => "Tuesday",
            Self::We => "Wednesday",
            Self::Th => "Thursday",
            Self::Fr => "Friday",
            Self::Sa => "Saturday",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ByDay {
    pub day: Weekday,
    pub offset: i32,
}

impl ByDay {
    fn parse(token: &str) -> Option<Self> {
        let token = token.trim().to_ascii_uppercase();
        if token.len() < 2 {
            return None;
        }
        let (offset_part, day_part) = token.split_at(token.len() - 2);
        let day = Weekday::parse(day_part)?;
        let offset = if offset_part.is_empty() {
            0
        } else {
            offset_part.parse::<i32>().ok()?
        };
        Some(Self { day, offset })
    }

    fn serialize(self) -> String {
        if self.offset == 0 {
            self.day.code().to_string()
        } else {
            format!("{}{}", self.offset, self.day.code())
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recur {
    pub frequency: Frequency,
    pub interval: Option<i64>,
    pub count: Option<i64>,
    pub until: Option<String>,
    pub by_day: Vec<ByDay>,
    pub by_month_day: Vec<i64>,
    pub extra: Vec<(String, String)>,
}

impl Recur {
    pub fn parse(input: &str) -> Option<Self> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return None;
        }
        if !trimmed.contains('=') {
            if let Some(frequency) = Frequency::legacy(trimmed) {
                return Some(Self {
                    frequency,
                    interval: None,
                    count: None,
                    until: None,
                    by_day: Vec::new(),
                    by_month_day: Vec::new(),
                    extra: Vec::new(),
                });
            }
        }
        let body = trimmed
            .strip_prefix("RRULE:")
            .or_else(|| trimmed.strip_prefix("rrule:"))
            .unwrap_or(trimmed);
        let mut frequency = None;
        let mut interval = None;
        let mut count = None;
        let mut until = None;
        let mut by_day = Vec::new();
        let mut by_month_day = Vec::new();
        let mut extra = Vec::new();
        for part in body.split(';') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let Some((key, value)) = part.split_once('=') else {
                continue;
            };
            let key = key.trim().to_ascii_uppercase();
            let value = value.trim();
            match key.as_str() {
                "FREQ" => frequency = Frequency::parse(value),
                "INTERVAL" => {
                    interval = value
                        .parse::<i64>()
                        .ok()
                        .filter(|interval| *interval > 0);
                }
                "COUNT" => {
                    count = value.parse::<i64>().ok().filter(|count| *count > 0);
                }
                "UNTIL" => {
                    let value = value.to_ascii_uppercase();
                    if !value.is_empty() {
                        until = Some(value);
                    }
                }
                "BYDAY" => {
                    by_day = value.split(',').filter_map(ByDay::parse).collect();
                }
                "BYMONTHDAY" => {
                    by_month_day = value
                        .split(',')
                        .filter_map(|part| part.trim().parse::<i64>().ok())
                        .collect();
                }
                "RSCALE" | "SKIP" => {}
                _ => extra.push((key, value.to_string())),
            }
        }
        Some(Self {
            frequency: frequency?,
            interval,
            count,
            until,
            by_day,
            by_month_day,
            extra,
        })
    }

    pub fn serialize(&self) -> String {
        let mut parts = vec![format!("FREQ={}", self.frequency.name())];
        if let Some(until) = self.until.as_deref().filter(|value| !value.is_empty()) {
            parts.push(format!("UNTIL={until}"));
        }
        if let Some(count) = self.count.filter(|count| *count > 0) {
            parts.push(format!("COUNT={count}"));
        }
        if let Some(interval) = self.interval.filter(|interval| *interval > 1) {
            parts.push(format!("INTERVAL={interval}"));
        }
        if !self.by_month_day.is_empty() {
            let values = self
                .by_month_day
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(",");
            parts.push(format!("BYMONTHDAY={values}"));
        }
        if !self.by_day.is_empty() {
            let values = self
                .by_day
                .iter()
                .map(|day| day.serialize())
                .collect::<Vec<_>>()
                .join(",");
            parts.push(format!("BYDAY={values}"));
        }
        for (key, value) in &self.extra {
            parts.push(format!("{key}={value}"));
        }
        parts.join(";")
    }

    pub fn is_last_day_of_month(&self) -> bool {
        self.frequency == Frequency::Monthly
            && self.by_day.is_empty()
            && self.by_month_day == [-1]
    }

    pub fn has_day_string(&self) -> bool {
        ((self.frequency == Frequency::Weekly || self.frequency == Frequency::Monthly)
            && !self.by_day.is_empty())
            || self.is_last_day_of_month()
    }

    fn day_string(&self) -> Option<String> {
        if self.is_last_day_of_month() {
            return Some("the last day".into());
        }
        if self.frequency == Frequency::Weekly && !self.by_day.is_empty() {
            return Some(
                self.by_day
                    .iter()
                    .map(|day| day.day.short())
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
        if self.frequency == Frequency::Monthly {
            let day = self.by_day.first()?;
            let nth = match day.offset {
                -1 => "last".to_string(),
                1 => "first".to_string(),
                2 => "second".to_string(),
                3 => "third".to_string(),
                4 => "fourth".to_string(),
                5 => "fifth".to_string(),
                _ => return None,
            };
            return Some(format!("every {nth} {}", day.day.long()));
        }
        None
    }
}

pub fn from_calendar_rrule(value: &str) -> Option<String> {
    let body = value.trim();
    let body = body
        .strip_prefix("RRULE:")
        .or_else(|| body.strip_prefix("rrule:"))
        .unwrap_or(body);
    let recur = Recur::parse(body)?;
    let single_frequency = body.split(';').filter(|part| !part.trim().is_empty()).count() == 1;
    if single_frequency {
        let legacy = match recur.frequency {
            Frequency::Daily => Some("daily"),
            Frequency::Weekly => Some("weekly"),
            Frequency::Monthly => Some("monthly"),
            Frequency::Yearly => Some("yearly"),
            _ => None,
        };
        if let Some(legacy) = legacy {
            return Some(legacy.into());
        }
    }
    Some(recur.serialize())
}

pub fn to_calendar_rrule(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.contains(['\r', '\n']) {
        return None;
    }
    if let Some(frequency) = Frequency::legacy(trimmed) {
        return Some(format!("RRULE:FREQ={}", frequency.name()));
    }
    let recur = Recur::parse(trimmed)?;
    Some(format!("RRULE:{}", recur.serialize()))
}

pub fn display(value: Option<&str>) -> String {
    let Some(raw) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return "Does not repeat".into();
    };
    let Some(recur) = Recur::parse(raw) else {
        return raw.to_string();
    };
    let today = Local::now().date_naive();
    let interval = recur.interval.unwrap_or(1).max(1);
    let count = recur.count.unwrap_or(0);
    let until = recur
        .until
        .as_deref()
        .and_then(|value| full_date(value, today));
    let day_string = if recur.has_day_string() {
        recur.day_string()
    } else {
        None
    };
    let times = if count == 1 { "time" } else { "times" };
    let frequency_label = if interval <= 1 {
        recur.frequency.single_label().to_string()
    } else {
        recur.frequency.plural_unit(interval)
    };
    let prefix = if interval <= 1 {
        format!("Repeats {frequency_label}")
    } else {
        format!("Repeats every {frequency_label}")
    };
    if let Some(day_string) = day_string {
        if count > 0 {
            format!("{prefix} on {day_string}, occurs {count} {times}")
        } else if let Some(until) = until {
            format!("{prefix} on {day_string}, ends on {until}")
        } else {
            format!("{prefix} on {day_string}")
        }
    } else if count > 0 {
        format!("{prefix}, occurs {count} {times}")
    } else if let Some(until) = until {
        format!("{prefix}, ends on {until}")
    } else {
        prefix
    }
}

fn full_date(value: &str, today: NaiveDate) -> Option<String> {
    let date_part = value.split('T').next().unwrap_or(value);
    let date = NaiveDate::parse_from_str(date_part, "%Y%m%d").ok()?;
    let month = match date.month() {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        _ => "December",
    };
    if date.year() == today.year() {
        Some(format!("{month} {}", date.day()))
    } else {
        Some(format!("{month} {}, {}", date.day(), date.year()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_legacy_and_custom_rules() {
        let legacy = Recur::parse("weekly").expect("legacy");
        assert_eq!(legacy.frequency, Frequency::Weekly);
        assert_eq!(legacy.serialize(), "FREQ=WEEKLY");

        let custom = Recur::parse("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;COUNT=5").expect("custom");
        assert_eq!(custom.interval, Some(2));
        assert_eq!(custom.count, Some(5));
        assert_eq!(
            custom.by_day,
            vec![
                ByDay { day: Weekday::Mo, offset: 0 },
                ByDay { day: Weekday::We, offset: 0 }
            ]
        );
        assert_eq!(custom.serialize(), "FREQ=WEEKLY;COUNT=5;INTERVAL=2;BYDAY=MO,WE");
    }

    #[test]
    fn formats_summaries_like_mobile_app() {
        assert_eq!(
            display(Some("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;COUNT=5")),
            "Repeats every 2 weeks on Mon, Wed, occurs 5 times"
        );
        assert_eq!(
            display(Some("FREQ=MONTHLY;BYMONTHDAY=-1")),
            "Repeats monthly on the last day"
        );
        assert_eq!(
            display(Some("FREQ=MONTHLY;BYDAY=2TU")),
            "Repeats monthly on every second Tuesday"
        );
        assert_eq!(
            display(Some("FREQ=DAILY;UNTIL=20990102")),
            "Repeats daily, ends on January 2, 2099"
        );
        assert_eq!(display(None), "Does not repeat");
    }

    #[test]
    fn converts_calendar_rrules() {
        assert_eq!(from_calendar_rrule("FREQ=WEEKLY").as_deref(), Some("weekly"));
        assert_eq!(
            from_calendar_rrule("FREQ=WEEKLY;BYDAY=MO,WE").as_deref(),
            Some("FREQ=WEEKLY;BYDAY=MO,WE")
        );
        assert_eq!(
            to_calendar_rrule("FREQ=WEEKLY;INTERVAL=2").as_deref(),
            Some("RRULE:FREQ=WEEKLY;INTERVAL=2")
        );
        assert_eq!(
            to_calendar_rrule("monthly").as_deref(),
            Some("RRULE:FREQ=MONTHLY")
        );
    }
}
