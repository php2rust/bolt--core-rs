//! `LocaleExtension::localdate()`: a date with the names of months and days
//! in a language, as `translatedFormat()` of Carbon writes them.

use std::collections::HashMap;
use std::sync::LazyLock;

use php2rs_compatibility_tools::date::object::{date_of, thrown};
use php2rs_compatibility_tools::date::{DateTimeImmutable, DateTimeZone};
use php2rs_compatibility_tools::value::Value;
use serde::Deserialize;

use crate::entity::Outcome;
use crate::locale::html_lang;
use crate::site;
use crate::support::arr;

/// The names in one language, written by `scripts/record/locales.php`.
#[derive(Deserialize)]
struct Names {
    /// After the number of a day.
    months: Vec<String>,
    months_alone: Vec<String>,
    short_months: Vec<String>,
    short_months_alone: Vec<String>,
    /// From Sunday.
    days: Vec<String>,
    short_days: Vec<String>,
    /// For each hour.
    upper_meridiems: Vec<String>,
    lower_meridiems: Vec<String>,
    /// For each day of a month.
    suffixes: Vec<String>,
}

static NAMES: LazyLock<HashMap<String, Names>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../data/locales/dates.json")).unwrap_or_default()
});

/// The names for a locale, those of its language, or the English ones.
fn names(locale: &str) -> Option<&'static Names> {
    let language = locale.split(['_', '-']).next().unwrap_or_default();
    NAMES
        .get(locale)
        .or_else(|| NAMES.get(language))
        .or_else(|| NAMES.get("en"))
}

/// What stands before the name of a month, for the languages in which the
/// name changes after the number of a day.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Before {
    Day,
    /// A day and then a space or a word of the date itself.
    DayAndGap,
    Other,
}

impl Before {
    const fn after_gap(self) -> Self {
        match self {
            Self::Other => Self::Other,
            Self::Day | Self::DayAndGap => Self::DayAndGap,
        }
    }
}

/// `translatedFormat()`.
fn format(date: &DateTimeImmutable, format: &str, names: &Names) -> String {
    let number = |code: &str| date.format(code).parse::<usize>().unwrap_or(0);
    let name = |list: &[String], index: usize| list.get(index).cloned().unwrap_or_default();
    let month = number("n").saturating_sub(1);
    let mut result = String::new();
    let mut before = Before::Other;
    let mut chars = format.chars();
    while let Some(c) = chars.next() {
        let is_after_day = before == Before::DayAndGap;
        let mut next = Before::Other;
        match c {
            '\\' => {
                result.extend(chars.next());
                next = before;
            }
            'F' if is_after_day => result.push_str(&name(&names.months, month)),
            'F' => result.push_str(&name(&names.months_alone, month)),
            'M' if is_after_day => result.push_str(&name(&names.short_months, month)),
            'M' => result.push_str(&name(&names.short_months_alone, month)),
            'l' => result.push_str(&name(&names.days, number("w"))),
            'D' => result.push_str(&name(&names.short_days, number("w"))),
            'A' => result.push_str(&name(&names.upper_meridiems, number("G"))),
            'a' => result.push_str(&name(&names.lower_meridiems, number("G"))),
            'S' => {
                result.push_str(&name(&names.suffixes, number("j").saturating_sub(1)));
                next = before.after_gap();
            }
            c if c.is_ascii_alphabetic() => {
                result.push_str(&date.format(c.encode_utf8(&mut [0; 4])));
                if matches!(c, 'd' | 'j' | 't') {
                    next = Before::Day;
                }
            }
            c => {
                result.push(c);
                next = match c {
                    c if c.is_whitespace() => before.after_gap(),
                    '.' if before == Before::Day => Before::Day,
                    _ => Before::Other,
                };
            }
        }
        before = next;
    }
    result
}

/// `localdate()`: `date` is a date, a text or a time, and an empty value is
/// the time now.
pub fn local_date(
    date: &Value,
    pattern: Option<&str>,
    locale: Option<&str>,
    timezone: Option<&str>,
) -> Outcome<String> {
    let date = match date_of(date) {
        Some(date) => date,
        None if !date.is_truthy() => DateTimeImmutable::now(),
        None => {
            let text = match date {
                Value::Int(time) => format!("@{time}"),
                date => arr::text(date),
            };
            DateTimeImmutable::new(&text, None).map_err(|error| thrown(&error))?
        }
    };
    let site = site::current()?;
    let config = site.config();
    let pattern = pattern.map_or_else(|| config.text("general/date_format"), str::to_owned);
    let locale = match locale {
        Some(locale) => locale.to_owned(),
        None => html_lang()?,
    };
    let configured = config.text("general/timezone");
    let timezone = timezone.unwrap_or(&configured);
    let date = if timezone.is_empty() {
        date
    } else {
        let zone = DateTimeZone::new(timezone).map_err(|error| thrown(&error))?;
        date.set_timezone(&zone)
    };
    Ok(names(&locale).map_or_default(|names| self::format(&date, &pattern, names)))
}
