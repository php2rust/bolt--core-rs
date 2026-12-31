//! The name of a browser, as `ua-parser/uap-php` gives it for the list of the
//! active sessions.

use std::borrow::Cow;
use std::sync::OnceLock;

use ua_parser::{Extractor, Regexes, os, user_agent};

/// The expressions of the package, with those that find a device left out.
const EXPRESSIONS: &str = include_str!("../../resources/uap-core/regexes.yaml");

/// The parts of the file that this module uses.
#[derive(serde::Deserialize)]
struct Expressions {
    user_agent_parsers: Vec<user_agent::Parser<'static>>,
    os_parsers: Vec<os::Parser<'static>>,
}

fn extractor() -> Option<&'static Extractor<'static>> {
    static EXTRACTOR: OnceLock<Option<Extractor<'static>>> = OnceLock::new();
    let make = || {
        let expressions: Expressions = serde_saphyr::from_str(EXPRESSIONS).ok()?;
        let regexes = Regexes {
            user_agent_parsers: expressions.user_agent_parsers,
            os_parsers: expressions.os_parsers,
            device_parsers: Vec::new(),
        };
        Extractor::try_from(regexes).ok()
    };
    EXTRACTOR.get_or_init(make).as_ref()
}

/// `toString()`: the family with the numeric parts of its version.
fn with_version(family: &str, parts: &[Option<&str>]) -> String {
    let is_number =
        |part: &&str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let parts: Vec<&str> = parts.iter().copied().flatten().filter(is_number).collect();
    let version = parts.join(".");
    // `array_filter()` also removes a "0".
    let texts = [family, version.as_str()].into_iter();
    texts
        .filter(|text| !matches!(*text, "" | "0"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The browser and the operating system, such as
/// `Chrome 126.0.0/Windows 10`.
pub fn describe(header: &str) -> String {
    let other = || "Other".to_owned();
    let Some(extractor) = extractor() else {
        return format!("{}/{}", other(), other());
    };
    let browser = extractor.ua.extract(header).map_or_else(other, |found| {
        with_version(&found.family, &[found.major, found.minor, found.patch])
    });
    let system = extractor.os.extract(header).map_or_else(other, |found| {
        let parts = [&found.major, &found.minor, &found.patch, &found.patch_minor];
        with_version(&found.os, &parts.map(Option::<Cow<'_, str>>::as_deref))
    });
    format!("{browser}/{system}")
}
