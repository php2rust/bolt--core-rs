//! Port of `src/Utils/Excerpt.php`, and of the short texts of
//! `src/Utils/Html.php`.

use php2rs_compatibility_tools::regex::{Pcre, preg_quote};
use php2rs_compatibility_tools::value::strip_tags::strip_tags;

use crate::support::str;

/// The mark for the text that is left out.
const ELLIPSIS: char = '…';

/// The shortest part of a word that can be at the end of a short text.
const SHORTEST_PART: usize = 3;

/// `strip_tags($text)`.
pub fn without_tags(text: &str) -> String {
    String::from_utf8_lossy(&strip_tags(text.as_bytes(), b"")).into_owned()
}

/// `Html::trimText()`: the text without HTML, not longer than `length`.
pub fn trim_text(text: &str, length: i64) -> String {
    let text = str::clean_whitespace(&without_tags(text));
    let text: Vec<char> = text.chars().filter(|c| *c >= ' ').collect();
    let length = usize::try_from(length).unwrap_or(0);
    if text.len() <= length {
        return text.into_iter().collect();
    }
    let cut = length.saturating_sub(1);
    let mut kept = &text[..cut];
    if text[cut] != ' '
        && let Some(space) = kept.iter().rposition(|c| *c == ' ')
        && kept.len() - space < SHORTEST_PART
    {
        kept = &kept[..space];
    }
    kept.iter().chain([&ELLIPSIS]).collect()
}

/// `Excerpt::getExcerpt()`: a short text, around the words of `focus` when it
/// has some.
pub fn excerpt(text: &str, length: i64, focus: Option<&str>) -> String {
    let short = match focus.filter(|focus| !focus.is_empty() && *focus != "0") {
        Some(focus) => relevant(focus, text, length),
        None => trim_text(text, length),
    };
    str::clean_whitespace(&short)
}

/// Lower case for a comparison, with as many characters as the text has.
fn folded(text: &str) -> Vec<char> {
    text.chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect()
}

/// `extractLocations()`: where the words are, in their order.
fn locations(words: &[&str], text: &[char]) -> Vec<usize> {
    let mut found = Vec::new();
    for word in words {
        let word = folded(word);
        if word.is_empty() {
            continue;
        }
        let mut at = 0;
        while at + word.len() <= text.len() {
            if text[at..].starts_with(&word) {
                found.push(at);
                at += word.len();
            } else {
                at += 1;
            }
        }
    }
    found.sort_unstable();
    found.dedup();
    found
}

/// `determineSnipLocation()`: the start of the part in which the words are
/// nearest to each other.
fn snip_location(locations: &[usize], before: usize) -> usize {
    let mut start = locations.first().copied().unwrap_or(0);
    let mut smallest = usize::MAX;
    if locations.len() > 2 {
        for index in 1..locations.len() {
            let pair = match locations.get(index + 1) {
                Some(next) => next - locations[index],
                None => locations[index] - locations[index - 1],
            };
            if pair < smallest {
                smallest = pair;
                start = locations[index];
            }
        }
    }
    start.saturating_sub(before)
}

/// `extractRelevant()`: the words are in `<mark>` elements.
fn relevant(focus: &str, text: &str, length: i64) -> String {
    let text = without_tags(text);
    let words: Vec<&str> = focus.split(' ').collect();
    let length = usize::try_from(length).unwrap_or(0);
    let characters: Vec<char> = text.chars().collect();
    if characters.len() <= length {
        return text;
    }
    let mut start = snip_location(&locations(&words, &folded(&text)), length / 6);
    let rest = characters.len() - start;
    if rest < length {
        start = start.saturating_sub(rest.div_ceil(2));
    }
    let end = (start + length).min(characters.len());
    let mut part: String = characters[start..end].iter().collect();
    if end < characters.len() {
        // PHP looks for the last word here, but finds the space that it has
        // just added, so the text stays as it is.
        part.push(ELLIPSIS);
    }
    if start != 0 {
        // Without a space PHP removes the first character.
        let skipped = part.find(' ').map_or_else(
            || part.chars().next().map_or(0, char::len_utf8),
            |at| at + 1,
        );
        part = format!("{ELLIPSIS}{}", &part[skipped..]);
    }
    for word in words.iter().filter(|word| !matches!(**word, "" | "0")) {
        part = marked(&part, word);
    }
    part
}

fn marked(text: &str, word: &str) -> String {
    let word = String::from_utf8_lossy(&preg_quote(word.as_bytes(), Some(b'/'))).into_owned();
    Pcre::new(format!("/({word})/i").as_bytes())
        .ok()
        .and_then(|pattern| pattern.replace(text.as_bytes(), b"<mark>$1</mark>").ok())
        .map_or_else(
            || text.to_owned(),
            |marked| String::from_utf8_lossy(&marked).into_owned(),
        )
}
