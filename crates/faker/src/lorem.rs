//! Port of `Provider/Lorem.php`.

use crate::{choose, random};

/// `ucwords()` of one word.
fn capitalized(word: &str) -> String {
    let mut characters = word.chars();
    characters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(characters).collect()
    })
}

/// `randomizeNbElements()`: between 60 and 140 percent of a number, plus one.
pub fn about(count: i64) -> i64 {
    count * random(60, 140) / 100 + 1
}

pub fn word() -> String {
    choose("word").unwrap_or_default()
}

pub fn words(count: i64) -> Vec<String> {
    (0..count).map(|_| word()).collect()
}

/// A sentence with a number of words; `variable` makes the number different
/// each time.
pub fn sentence(count: i64, variable: bool) -> String {
    if count <= 0 {
        return String::new();
    }
    let count = if variable { about(count) } else { count };
    let mut words = words(count);
    if let Some(first) = words.first_mut() {
        *first = capitalized(first);
    }
    format!("{}.", words.join(" "))
}

pub fn sentences(count: i64) -> Vec<String> {
    (0..count).map(|_| sentence(6, true)).collect()
}

pub fn paragraph(count: i64, variable: bool) -> String {
    if count <= 0 {
        return String::new();
    }
    let count = if variable { about(count) } else { count };
    sentences(count).join(" ")
}

pub fn paragraphs(count: i64) -> Vec<String> {
    (0..count).map(|_| paragraph(3, true)).collect()
}

/// `text()`: sentences or words that are together not longer than `most`
/// characters. PHP refuses less than 5, and here that gives nothing.
pub fn text(most: usize) -> String {
    if most < 5 {
        return String::new();
    }
    let next: fn() -> String = match most {
        ..25 => word,
        25..100 => || sentence(6, true),
        _ => || paragraph(3, true),
    };
    let mut parts: Vec<String> = Vec::new();
    while parts.is_empty() {
        let mut size = 0;
        while size < most {
            let separator = if size > 0 { " " } else { "" };
            let part = format!("{separator}{}", next());
            size += part.len();
            parts.push(part);
        }
        parts.pop();
    }
    let text = parts.concat();
    if most < 25 {
        return format!("{}.", capitalized(&text));
    }
    text
}
