//! Port of `Provider/Internet.php`.

use crate::number::bothify;
use crate::{choose, words};

/// `transliterate()` for the names of `en_US`, which are ASCII: only what an
/// address can have, in small letters and without dots at the end.
fn for_address(name: &str) -> String {
    let characters = name.chars();
    let name: String = characters
        .filter(|character| character.is_ascii_alphanumeric() || "_.".contains(*character))
        .collect();
    let name = name.to_ascii_lowercase().replace("..", ".");
    name.trim_end_matches('.').to_owned()
}

pub fn user_name() -> String {
    for_address(&bothify(&choose("userName").unwrap_or_default()))
}

pub fn domain_word() -> String {
    for_address(&choose("lastName").unwrap_or_default())
}

pub fn domain_name() -> String {
    let word = domain_word();
    format!("{word}.{}", choose("tld").unwrap_or_default())
}

pub fn email() -> String {
    choose("email").unwrap_or_default()
}

/// An address at a domain that nobody can have.
pub fn safe_email() -> String {
    let name = user_name();
    format!("{name}@{}", choose("safeEmailDomain").unwrap_or_default())
}

pub fn url() -> String {
    choose("url").unwrap_or_default()
}

pub fn slug(count: i64, variable: bool) -> String {
    if count <= 0 {
        return String::new();
    }
    let count = if variable {
        crate::lorem::about(count)
    } else {
        count
    };
    words(count).join("-")
}
