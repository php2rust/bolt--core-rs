//! Port of `src/Slugify.php` of `cocur/slugify` with its default options.

use std::collections::HashMap;
use std::sync::LazyLock;

/// The rules of all rule sets that are active by default, in one map. They
/// are recorded from `DefaultRuleProvider` with `scripts/record/slugify.php`.
static RULES: LazyLock<Rules> = LazyLock::new(|| {
    let replacements: HashMap<String, String> =
        serde_json::from_str(include_str!("../../data/slugify/rules.json")).unwrap_or_default();
    let longest = replacements
        .keys()
        .map(String::len)
        .max()
        .unwrap_or_default();
    Rules {
        replacements,
        longest,
    }
});

struct Rules {
    replacements: HashMap<String, String>,
    /// The bytes of the longest text that a rule replaces.
    longest: usize,
}

impl Rules {
    /// `strtr($text, $rules)`: the longest rule wins at each position, and a
    /// replacement is not replaced again.
    fn apply(&self, text: &str) -> String {
        let mut result = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(first) = rest.chars().next() {
            let longest = self.longest.min(rest.len());
            let found = (1..=longest)
                .rev()
                .filter_map(|length| rest.get(..length))
                .find_map(|part| Some((part.len(), self.replacements.get(part)?)));
            if let Some((length, replacement)) = found {
                result.push_str(replacement);
                rest = &rest[length..];
            } else {
                result.push(first);
                rest = &rest[first.len_utf8()..];
            }
        }
        result
    }
}

/// The characters that stay in a slug.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Characters {
    /// The pattern `[^A-Za-z0-9]+` finds the others.
    LettersAndDigits,
    /// The pattern `[^a-z0-9_ -]+` finds the others.
    Name,
}

impl Characters {
    const fn keep(self, c: char) -> bool {
        match self {
            Self::LettersAndDigits => c.is_ascii_alphanumeric(),
            Self::Name => {
                c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | ' ' | '-')
            }
        }
    }
}

/// `Slugify::slugify()`: `separator` replaces each group of other characters,
/// but not at the start and at the end.
pub fn slugify(text: &str, characters: Characters, separator: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut in_gap = false;
    for c in RULES.apply(text).to_lowercase().chars() {
        let keep = characters.keep(c);
        if keep {
            result.push(c);
        } else if !in_gap {
            result.push_str(separator);
        }
        in_gap = !keep;
    }
    if separator.is_empty() {
        return result;
    }
    result
        .trim_start_matches(separator)
        .trim_end_matches(separator)
        .to_owned()
}
