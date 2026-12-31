//! The dates of the entities.

use php2rs_compatibility_tools::date::object::{DateTime, date_of};
use php2rs_compatibility_tools::date::{DateTimeImmutable, DateTimeZone};
use php2rs_compatibility_tools::value::{Thrown, Value};

use crate::entity::Outcome;

/// `new DateTime()`.
pub fn now() -> Value {
    DateTime::object(DateTimeImmutable::now())
}

/// `(new DateTime())->modify('+' . $seconds . ' second')`.
pub fn in_seconds(seconds: i64) -> Value {
    let now = DateTimeImmutable::now();
    let later = now.modify(&format!("{seconds:+} second"));
    DateTime::object(later.unwrap_or(now))
}

fn utc() -> Option<DateTimeZone> {
    DateTimeZone::new("UTC").ok()
}

/// `convertToLocalFromDatabase()`: the database has the time in UTC, and
/// Doctrine reads it as a local time.
pub fn from_database(value: &Value) -> Value {
    let Some(date) = date_of(value) else {
        return Value::Null;
    };
    let text = date.format("Y-m-d H:i:s");
    DateTimeImmutable::new(&text, utc().as_ref()).map_or(Value::Null, |utc| {
        DateTime::object(utc.set_timezone(&date.get_timezone()))
    })
}

/// `convertToUTCFromLocal()`: `null` for a date before the year 1, which
/// MySQL refuses.
pub fn to_utc(value: &Value) -> Value {
    let (Some(date), Some(utc)) = (date_of(value), utc()) else {
        return Value::Null;
    };
    let date = date.set_timezone(&utc);
    let is_valid = date.format("Y").parse::<i64>().is_ok_and(|year| year >= 1);
    if is_valid {
        DateTime::object(date)
    } else {
        Value::Null
    }
}

/// `new Carbon($text)`.
pub fn parse(text: &str) -> Outcome<Value> {
    DateTimeImmutable::new(text, None)
        .map(DateTime::object)
        .map_err(|error| {
            Thrown::new(
                "Carbon\\Exceptions\\InvalidFormatException",
                error.to_string(),
                0,
            )
        })
}

/// The time of a date in seconds, `None` when there is no date.
pub fn timestamp(value: &Value) -> Option<i64> {
    date_of(value).map(|date| date.get_timestamp())
}
