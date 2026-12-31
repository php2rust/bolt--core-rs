//! Port of `src/Utils/LocaleHelper.php` and `src/Utils/FlagMaster.php`: the
//! locales of a site.

use std::collections::HashMap;
use std::sync::LazyLock;

use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value};
use serde::Deserialize;
use symfony_intl::locales::Locales;

use crate::canonical::{Link, route_of};
use crate::entity::Outcome;
use crate::repository::content;
use crate::routing::{Target, thrown};
use crate::services::Services;
use crate::site::{self, Site};
use crate::support::arr;

mod date;

pub use date::local_date;

/// The tables of `LocaleHelper`, written by `scripts/record/locales.php`.
#[derive(Default, Deserialize)]
struct Tables {
    /// The codes of the flags.
    flags: Vec<String>,
    /// The flag for a language.
    countries: HashMap<String, String>,
}

static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/locales/flags.json")).unwrap_or_default()
});

/// `getFlagCode()`.
fn flag(language: &str, region: Option<&str>) -> String {
    let region = region.filter(|region| TABLES.flags.iter().any(|flag| flag == region));
    let code = region.unwrap_or(language).to_lowercase();
    TABLES.countries.get(&code).cloned().unwrap_or(code)
}

/// `FlagMaster::emojiFlag()`: two letters as the characters of a flag.
/// `None` for a code that has other characters, which is an exception in PHP.
fn emoji(flag: &str) -> Option<String> {
    let flag = match flag {
        "uk" => "gb",
        "an" => "nl",
        "ap" => "un",
        flag if flag.chars().count() < 2 => return None,
        flag => flag,
    };
    flag.chars()
        .map(|c| {
            let index = u32::from(c).checked_sub(u32::from('a'))?;
            char::from_u32(0x1_f1e6 + index).filter(|_| index < 26)
        })
        .collect()
}

/// A code such as `nl` or `en_GB`, from one such as `en-gb`.
pub fn normalized(code: &str) -> String {
    let mut parts = code.split(['_', '-']);
    let language = parts.next().unwrap_or_default().to_lowercase();
    match parts.next() {
        Some(region) => format!("{language}_{}", region.to_uppercase()),
        None => language,
    }
}

/// `localeInfo()`: the names and the flag of a locale.
pub fn info(code: &str) -> Outcome<PhpArray> {
    let code = normalized(code);
    let (language, region) = match code.split_once('_') {
        Some((language, region)) => (language, Some(region)),
        None => (code.as_str(), None),
    };
    let flag = flag(language, region);
    let emoji =
        emoji(&flag).ok_or_else(|| Thrown::new("Exception", "Illegal value argument char", 0))?;
    let name = |shown_in: Option<&str>| {
        Locales::get_name(&code, shown_in).unwrap_or_else(|_| "unknown".to_owned())
    };
    let mut info = PhpArray::new();
    info.insert("name", name(None).into());
    info.insert("localizedname", name(Some(&code)).into());
    let mut result = PhpArray::new();
    result.insert("code", code.as_str().into());
    result.insert("flag", flag.into());
    result.insert("emoji", emoji.into());
    for (key, value) in &info {
        result.insert(key.clone(), value.clone());
    }
    Ok(result)
}

/// Which locales a list has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Those of the content types.
    Content,
    /// Those of the site.
    All,
    /// These.
    These(Vec<String>),
}

impl Choice {
    /// The codes, always with the default locale.
    fn codes(self, site: &Site, services: &Services) -> Vec<String> {
        let mut codes = match self {
            Self::These(codes) => codes,
            Self::All => services.locales().to_vec(),
            Self::Content => content_locales(site),
        };
        if !codes.iter().any(|code| code == site.default_locale()) {
            codes.push(site.default_locale().to_owned());
        }
        codes
    }
}

/// `getContentLocales()`.
fn content_locales(site: &Site) -> Vec<String> {
    let mut locales = Vec::new();
    for definition in site.section("contenttypes").values().map(arr::cast) {
        let own = arr::isset(&definition, "locales").map_or_default(arr::cast);
        for locale in own.values().map(arr::text) {
            if !locales.contains(&locale) {
                locales.push(locale);
            }
        }
    }
    locales
}

/// The locale of the list that is the current one, `None` for a list without
/// the locale of the request and without the default locale.
fn current_of<'a>(codes: &'a [String], locale: &str, default: &str) -> Option<&'a String> {
    let is = |wanted: &str| codes.iter().find(|code| *code == wanted);
    is(locale).or_else(|| is(default))
}

/// `getHtmlLang()`: the locale of the page.
pub fn html_lang() -> Outcome<String> {
    let site = site::current()?;
    let services = site.services()?;
    let codes = Choice::Content.codes(&site, &services);
    let current = current_of(&codes, &services.locale(), site.default_locale());
    Ok(current.map_or_default(|code| normalized(code)))
}

/// `getLocales()`: the locales, with a link to the page in each of them.
pub fn list(choice: Choice) -> Outcome<Vec<PhpArray>> {
    let site = site::current()?;
    let services = site.services()?;
    let codes = choice.codes(&site, &services);
    let current = current_of(&codes, &services.locale(), site.default_locale());
    let link = route_of(&services.request());
    let id_or_slug = link.as_ref().and_then(|link| {
        ["id", "slugOrId"].iter().find_map(|name| {
            let value = arr::text(arr::isset(&link.parameters, name)?);
            Some((*name, value))
        })
    });
    let content = match id_or_slug {
        Some((name, value)) => match value.parse() {
            Ok(id) => content::by_id(services.manager(), id)?,
            Err(_) if name == "id" => None,
            Err(_) => content::by_slug(services.manager(), &value, None)?,
        },
        None => None,
    };
    codes
        .iter()
        .map(|code| {
            let mut locale = info(code)?;
            let mut link = link.clone();
            if let (Some(content), Some(link)) = (&content, &mut link) {
                link.parameters.insert(
                    "slugOrId",
                    content.slug(Some(code))?.map_or(Value::Null, Value::from),
                );
            }
            let address = match link {
                Some(link) => translated_link(&services, link, &arr::text_of(&locale, "code"))?,
                None => String::new(),
            };
            locale.insert("link", address.into());
            locale.insert("current", Value::Bool(current == Some(code)));
            Ok(locale)
        })
        .collect()
}

/// `getLink()`.
fn translated_link(services: &Services, mut link: Link, locale: &str) -> Outcome<String> {
    let name = if link.route == "bolt_content_edit" {
        link.parameters.remove(&"_locale".into());
        "edit_locale"
    } else {
        "_locale"
    };
    link.parameters.insert(name, locale.into());
    services
        .urls()
        .generate(&link.route, link.parameters, Target::Path)
        .map_err(|error| thrown(&error))
}
