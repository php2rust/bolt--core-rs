//! Port of `src/Str.php` of `bolt/common`.

use php2rs_compatibility_tools::value::Thrown;
use php2rs_compatibility_tools::value::random::random_int;

use crate::support::slugify::{self, Characters};

/// `Str::humanize()`: `someField_name` becomes `Some field name`.
pub fn humanize(text: &str) -> String {
    let mut words = String::with_capacity(text.len() + 4);
    let mut in_gap = false;
    for c in text.chars() {
        // `\s` of a pattern without the flag `u`: ASCII only.
        let gap = c == '_' || matches!(c, ' ' | '\t' | '\n' | '\x0b' | '\x0c' | '\r');
        if (gap || c.is_ascii_uppercase()) && !in_gap {
            words.push(' ');
        }
        if !gap {
            words.push(c);
        }
        in_gap = gap;
    }
    ucfirst(words.to_lowercase().trim_matches(PHP_WHITESPACE))
}

/// The characters that `trim()` removes.
pub const PHP_WHITESPACE: [char; 6] = [' ', '\t', '\n', '\r', '\0', '\x0b'];

/// `ucfirst()`: changes only an ASCII letter.
pub fn ucfirst(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        let mut result = String::from(first.to_ascii_uppercase());
        result.push_str(chars.as_str());
        result
    })
}

/// `ucwords()`: changes only ASCII letters.
pub fn ucwords(text: &str) -> String {
    let mut start = true;
    text.chars()
        .map(|c| {
            let result = if start { c.to_ascii_uppercase() } else { c };
            start = matches!(c, ' ' | '\t' | '\r' | '\n' | '\x0c' | '\x0b');
            result
        })
        .collect()
}

/// `Str::slug()`: lower case ASCII letters and digits, with `-` between them.
pub fn slug(text: &str) -> String {
    slugify::slugify(text, Characters::LettersAndDigits, "-")
}

/// `Str::makeSafe($text, true)`: a text for the name of a field.
pub fn make_safe_strict(text: &str, more: &str) -> String {
    slugify::slugify(&text.replace("&amp;", "&"), Characters::Name(more), "").replace(' ', "-")
}

/// `Str::makeSafe($text)`: the text without special characters, but with
/// those in `more`.
pub fn make_safe(text: &str, more: &str) -> String {
    slugify::slugify(&text.replace("&amp;", "&"), Characters::Text(more), "")
}

/// `Str::cleanWhitespace()`: one space for each group of white space.
pub fn clean_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `Str::generatePassword()`: 12 characters; the special ones are rare.
pub fn generate_password() -> Result<String, Thrown> {
    const LETTERS_AND_DIGITS: &str =
        "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    const SPECIAL: &str = r"-=~!@#$%^&*()_+,./<>?;:[]{}\|";
    const LENGTH: usize = 12;
    let pool: Vec<char> = LETTERS_AND_DIGITS
        .repeat(4)
        .chars()
        .chain(SPECIAL.chars())
        .collect();
    let last = i64::try_from(pool.len()).unwrap_or(i64::MAX) - 1;
    (0..LENGTH)
        .map(|_| random_int(0, last).map(|index| pool[usize::try_from(index).unwrap_or_default()]))
        .collect()
}
