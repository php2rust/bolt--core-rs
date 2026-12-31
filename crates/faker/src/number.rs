//! Port of the numbers and dates of `Core/Number.php`, `Provider/Base.php`,
//! `Provider/DateTime.php` and `Provider/Address.php`.

use std::iter;

use php2rs_compatibility_tools::date::DateTimeImmutable;
use php2rs_compatibility_tools::value::dateparse::strtotime;
use php2rs_compatibility_tools::value::numeric::round;
use php2rs_compatibility_tools::value::random::mt_rand;

use crate::random;

/// `mt_getrandmax()`.
const MAX: i64 = 2_147_483_647;

pub fn number_between(min: i64, max: i64) -> i64 {
    random(min, max)
}

pub fn random_digit() -> i64 {
    random(0, 9)
}

pub fn random_digit_not_null() -> i64 {
    random(1, 9)
}

/// `Miscellaneous::boolean()`: true in `chance` of 100 calls.
pub fn boolean(chance: i64) -> bool {
    random(1, 100) <= chance
}

/// A number that is `part` of [`MAX`] between two others.
#[expect(clippy::cast_precision_loss, reason = "the numbers have 31 bits")]
fn float(part: i64, decimals: i64, min: f64, max: f64) -> f64 {
    round(min + part as f64 / MAX as f64 * (max - min), decimals)
}

pub fn random_float(decimals: i64, min: f64, max: f64) -> f64 {
    float(random(0, MAX), decimals, min, max)
}

/// `Address::latitude()`. For the same seed, `mt_rand()` without arguments
/// gives another number than that with them.
pub fn latitude() -> f64 {
    float(mt_rand(), 6, -90.0, 90.0)
}

/// `Address::longitude()`.
pub fn longitude() -> f64 {
    float(mt_rand(), 6, -180.0, 180.0)
}

/// `DateTime::dateTime()`: the time stamp of a moment from 1970 to now.
pub fn date_time() -> i64 {
    random(0, DateTimeImmutable::now().get_timestamp())
}

/// `DateTime::dateTimeBetween()`: the time stamp of a moment between two times,
/// in the form of `strtotime()`. A text that is not a time means now.
pub fn date_time_between(start: &str, end: &str) -> i64 {
    let now = DateTimeImmutable::now().get_timestamp();
    let time = |text: &str| match strtotime(text.as_bytes(), now) {
        Ok(Some(time)) => time,
        _ => now,
    };
    let start = time(start);
    random(start, time(end))
}

/// Replaces each character `wildcard`, from left to right.
fn replaced(text: &str, wildcard: char, mut next: impl FnMut() -> char) -> String {
    let characters = text.chars();
    characters
        .map(|character| {
            if character == wildcard {
                next()
            } else {
                character
            }
        })
        .collect()
}

/// `numerify()`: digits for `#`, nine at a time, then those for `%`.
fn numerify(text: &str) -> String {
    /// The number of digits that one random number can give.
    const AT_ONCE: usize = 9;
    let mut left = text.matches('#').count();
    let mut digits = String::new();
    while left > 0 {
        let size = left.min(AT_ONCE);
        let largest = (0..size).fold(1, |power, _| power * 10) - 1;
        let number = random(0, largest).to_string();
        digits.extend(iter::repeat_n('0', size - number.len()));
        digits.push_str(&number);
        left -= size;
    }
    let mut digits = digits.chars();
    let text = replaced(text, '#', || digits.next().unwrap_or('0'));
    replaced(&text, '%', || character(b'0', random_digit_not_null()))
}

/// The character with a distance from another one.
fn character(first: u8, distance: i64) -> char {
    let distance = u8::try_from(distance).unwrap_or_default();
    char::from(first.saturating_add(distance))
}

/// `bothify()`: digits for `#`, letters for `?`, and one of these for `*`.
pub fn bothify(text: &str) -> String {
    let text = replaced(text, '*', || if random(0, 1) == 1 { '#' } else { '?' });
    replaced(&numerify(&text), '?', || character(b'a', random(0, 25)))
}
