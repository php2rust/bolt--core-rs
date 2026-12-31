//! Port of a part of `fakerphp/faker`: words, names and numbers for test data.
//!
//! The random numbers are those of PHP's `mt_rand()`. After [`seed`], the
//! functions give the same values as PHP when a program calls them in the same
//! order. The words are those of the locale `en_US`.

mod internet;
mod lorem;
mod number;

use std::collections::HashMap;
use std::sync::LazyLock;

pub use internet::{email, safe_email, slug, url, user_name};
pub use lorem::{paragraph, paragraphs, sentence, sentences, text, word, words};
pub use number::{
    boolean, date_time, date_time_between, latitude, longitude, number_between, random_digit,
    random_digit_not_null, random_float,
};
use php2rs_compatibility_tools::value::random::{mt_rand_range, mt_srand};

/// What each format chooses from: words, or texts with other formats between
/// `{{` and `}}`. The names are those of the methods in PHP.
static CHOICES: LazyLock<HashMap<String, Vec<String>>> =
    LazyLock::new(|| serde_json::from_str(include_str!("../data/en_US.json")).unwrap_or_default());

/// `Generator::seed()`.
pub fn seed(seed: i64) {
    mt_srand(seed);
}

/// `mt_rand($min, $max)`, which takes the two numbers in any order.
fn random(min: i64, max: i64) -> i64 {
    mt_rand_range(min.min(max), min.max(max)).unwrap_or(min)
}

/// `Base::randomElement()`: `None` when there is nothing to choose from.
pub fn random_element<T>(elements: &[T]) -> Option<&T> {
    let last = i64::try_from(elements.len()).ok()?.checked_sub(1)?;
    if last < 0 {
        return None;
    }
    elements.get(usize::try_from(random(0, last)).ok()?)
}

/// One of the choices of a format, with the formats in it.
fn choose(name: &str) -> Option<String> {
    random_element(CHOICES.get(name)?).map(|choice| parse(choice))
}

/// `Generator::parse()`: replaces `{{name}}` with the value of the format
/// `name`. A format that is not known stays as it is.
pub fn parse(text: &str) -> String {
    let mut parsed = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("{{") {
        parsed.push_str(before);
        let Some((name, end)) = after.split_once("}}") else {
            parsed.push_str("{{");
            rest = after;
            continue;
        };
        match format(name.trim()) {
            Some(value) => parsed.push_str(&value),
            None => parsed.extend(["{{", name, "}}"]),
        }
        rest = end;
    }
    parsed.push_str(rest);
    parsed
}

/// `Generator::format()`: the text of a format without arguments, such as
/// `name` or `jobTitle`, or `None` when the port does not have the format.
pub fn format(name: &str) -> Option<String> {
    Some(match name {
        "boolean" => boolean(50).then(|| "1".to_owned()).unwrap_or_default(),
        "bs" | "catchPhrase" => {
            let parts = (1..=3).filter_map(|part| choose(&format!("{name}{part}")));
            parts.collect::<Vec<_>>().join(" ")
        }
        "buildingNumber" | "secondaryAddress" | "postcode" => number::bothify(&choose(name)?),
        "domainName" => internet::domain_name(),
        "domainWord" => internet::domain_word(),
        "latitude" => latitude().to_string(),
        "longitude" => longitude().to_string(),
        "numberBetween" => number_between(0, 2_147_483_647).to_string(),
        "paragraph" => paragraph(3, true),
        "randomDigit" => random_digit().to_string(),
        "randomDigitNotNull" => random_digit_not_null().to_string(),
        "safeEmail" => safe_email(),
        "sentence" => sentence(6, true),
        "slug" => slug(6, true),
        "text" => text(200),
        "unixTime" => date_time().to_string(),
        "userName" => user_name(),
        name => return choose(name),
    })
}
