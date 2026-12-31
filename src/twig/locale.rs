//! Port of `src/Twig/LocaleExtension.php`, and of the filter `date` of
//! `FieldExtension.php`.

use php2rs_compatibility_tools::value::{PhpArray, Value};
use twig::runtime::{Call, R, core};

use crate::locale::{self, Choice};
use crate::site;
use crate::support::arr;
use crate::support::collection::{COLLECTION, Collection, unwrap};
use crate::twig::Arguments;

/// `translate()`.
pub fn translate(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let id = arguments.text(0)?;
    let domain = arguments.optional_text(2)?;
    let locale = arguments.optional_text(3)?;
    let services = site::current()?.services()?;
    let text = services.translator().trans(
        Some(id.as_bytes()),
        &arguments.array(1),
        domain.as_deref(),
        locale.as_deref(),
    )?;
    Ok(Value::String(text))
}

/// `getHtmlLang()`.
pub fn html_lang(_: &Call<'_>, _arguments: Vec<Value>) -> R {
    Ok(locale::html_lang()?.into())
}

/// `getLocales()`.
pub fn all(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let choice = if !arguments.value(0).is_null() {
        Choice::These(arguments.array(0).values().map(arr::text).collect())
    } else if arguments.is_on(1) {
        Choice::All
    } else {
        Choice::Content
    };
    let locales = locale::list(choice)?
        .into_iter()
        .map(|locale| Collection::value(COLLECTION, locale));
    Ok(Collection::value(COLLECTION, PhpArray::list(locales)))
}

/// The code of a locale that is a text or an entry of [`all`].
fn code(value: &Value) -> String {
    match unwrap(value) {
        Value::Array(locale) => arr::text_of(&locale, "code"),
        value => arr::text(&value),
    }
}

/// `getLocale()`.
pub fn info(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let info = locale::info(&code(Arguments(arguments).value(0)))?;
    Ok(Collection::value(COLLECTION, info))
}

/// `flag()`.
pub fn flag(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let info = locale::info(&code(Arguments(arguments).value(0)))?;
    let text = |name| arr::text_of(&info, name);
    Ok(format!(
        "<span class=\"fp mr-1 {}\" title=\"{} - {} / {}\"></span>",
        text("flag"),
        text("name"),
        text("localizedname"),
        text("code")
    )
    .into())
}

/// `FieldExtension::getDate()`: the format and the time zone are those of
/// the configuration when the template gives none.
pub fn date(call: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let site = site::current()?;
    let setting = |index: usize, name: &str| match arguments.value(index) {
        Value::Null => site.config().get(name).unwrap_or(Value::Null),
        value => value.clone(),
    };
    let date = arguments.value(0).clone();
    let is_interval = date
        .as_object()
        .is_some_and(|object| object.instance_of("DateInterval"));
    let format = if is_interval {
        arguments.value(1).clone()
    } else {
        setting(1, "general/date_format")
    };
    let timezone = setting(2, "general/timezone");
    core::format_date(call, vec![date, format, timezone])
}

/// `localdate()`.
pub fn local_date(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let format = arguments.optional_text(1)?;
    let locale = arguments.optional_text(2)?;
    let timezone = arguments.optional_text(3)?;
    let date = locale::local_date(
        arguments.value(0),
        format.as_deref(),
        locale.as_deref(),
        timezone.as_deref(),
    )?;
    Ok(date.into())
}
