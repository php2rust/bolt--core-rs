//! Port of `src/Utils/ContentHelper.php`, `src/Entity/ContentExtrasTrait.php`
//! and the parts of `src/Twig/ContentExtension.php` that describe a record:
//! its title, its excerpt, its image and its link.

use std::cell::Cell;
use std::sync::LazyLock;

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::html::html_entity_decode;
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value};
use regex::{Captures, Regex};

use crate::canonical::{self, Canonical, Link};
use crate::entity::field::kind::Role;
use crate::entity::{Content, Entity, Field, Outcome};
use crate::excerpt::{excerpt, trim_text};
use crate::locale::local_date;
use crate::security::voters::content as permission;
use crate::site;
use crate::support::arr;

/// The length of a title.
pub const TITLE_LENGTH: i64 = 120;
/// The length of an excerpt.
pub const EXCERPT_LENGTH: i64 = 280;

/// The names of fields that can be a title: English, Dutch, French, Spanish.
const TITLE_FIELDS: [&str; 12] = [
    "title",
    "name",
    "caption",
    "subject",
    "titel",
    "naam",
    "kop",
    "onderwerp",
    "nom",
    "sujet",
    "nombre",
    "sujeto",
];

/// A name in a format, such as `{title}`.
static PLACEHOLDER: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"\{([0-9A-Za-z_]+)\}").ok());

/// The form of a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Address {
    /// Only the path.
    Path,
    /// With the canonical name of the site.
    Canonical,
}

/// The pages of the site that a record can be, by the settings that name them.
const SPECIAL: [(&str, &str); 4] = [
    ("homepage", "homepage"),
    ("notfound", "404"),
    ("forbidden", "403"),
    ("maintenance", "maintenance"),
];

/// `Html::makeAbsoluteLink()`.
pub fn absolute_link(link: &str) -> String {
    if link.contains("://") || link.starts_with('/') {
        link.to_owned()
    } else {
        format!("/{link}")
    }
}

/// The locale of the request, `None` outside a request.
fn request_locale() -> Outcome<Option<String>> {
    Ok(site::current()?.locale().map(str::to_owned))
}

/// `isSuitable()`: the format in the definition of the content type.
fn format_of(content: &Content, name: &str) -> Outcome<Option<String>> {
    if content.id()?.unwrap_or(0) == 0 {
        return Ok(None);
    }
    let definition = content.definition()?.unwrap_or_default();
    let format = match arr::isset(&definition, name) {
        Some(Value::String(format)) => format.to_string_lossy().into_owned(),
        _ => return Ok(None),
    };
    Ok(Some(format).filter(|format| format.contains('{')))
}

/// `ContentExtension::getTitle()`.
pub fn title(content: &Content, locale: Option<&str>, length: i64) -> Outcome<String> {
    let locale = match locale.filter(|locale| !locale.is_empty()) {
        Some(locale) => Some(locale.to_owned()),
        None => request_locale()?,
    };
    let title = match format_of(content, "title_format")? {
        Some(format) => formatted(content, &format, locale.as_deref())?,
        None => title_of_fields(content, locale.as_deref())?,
    };
    Ok(trim_text(&title, length))
}

/// `getAnyTitle()`: the title in the first locale that has one.
fn any_title(content: &Content, length: i64) -> Outcome<String> {
    let mut locales = vec![String::new()];
    locales.extend(content.content_type_locales()?);
    for locale in locales {
        let title = title(content, Some(&locale), length)?;
        if !title.is_empty() && title != "0" {
            return Ok(title);
        }
    }
    Ok("(untitled)".to_owned())
}

/// `getTitleFieldsNames()`: the fields that the title has.
pub fn title_field_names(content: &Content) -> Outcome<Vec<String>> {
    if let Some(format) = format_of(content, "title_format")? {
        let names = PLACEHOLDER
            .iter()
            .flat_map(|name| name.captures_iter(&format));
        return Ok(names.map(|found| found[1].to_owned()).collect());
    }
    guessed_title_fields(content)
}

/// `guessTitleFields()`.
fn guessed_title_fields(content: &Content) -> Outcome<Vec<String>> {
    for name in TITLE_FIELDS {
        if content.has_field(name)? {
            return Ok(vec![name.to_owned()]);
        }
    }
    for field in content.fields()? {
        if field.is(Role::Excerptable) {
            return Ok(vec![field.name()?]);
        }
    }
    Ok(Vec::new())
}

/// `getFieldBasedTitle()`.
fn title_of_fields(content: &Content, locale: Option<&str>) -> Outcome<String> {
    let mut parts = Vec::new();
    for name in guessed_title_fields(content)? {
        let field = content.field(&name)?;
        if let Some(locale) = locale.filter(|locale| !locale.is_empty()) {
            field.set_current_locale(locale)?;
        }
        let mut value = field.parsed_value()?;
        if !value.is_truthy() {
            field.set_locale(Some(&field.default_locale()?))?;
            value = field.parsed_value()?;
        }
        parts.push(arr::text(&value));
    }
    Ok(parts.join(" "))
}

/// `ContentHelper::get()`: a format such as `{title} ({id})` with the values
/// of a record.
pub fn formatted(content: &Content, format: &str, locale: Option<&str>) -> Outcome<String> {
    let format = if format.is_empty() || format == "0" {
        "{title} (№ {id}, {status})"
    } else {
        format
    };
    let mut locale = locale
        .filter(|locale| !locale.is_empty())
        .map(str::to_owned);
    if locale.is_none() && !content.content_type_locales()?.is_empty() {
        locale = Some(content.content_type_default_locale()?);
    }
    let Some(pattern) = PLACEHOLDER.as_ref() else {
        return Ok(format.to_owned());
    };
    let mut failure = None;
    let text = pattern.replace_all(format, |found: &Captures<'_>| {
        placeholder(content, &found[1], locale.as_deref()).unwrap_or_else(|error| {
            failure.get_or_insert(error);
            String::new()
        })
    });
    if let Some(error) = failure {
        return Err(error);
    }
    Ok(String::from_utf8_lossy(&html_entity_decode(text.as_bytes())).into_owned())
}

/// The value for one name in a format.
fn placeholder(content: &Content, name: &str, locale: Option<&str>) -> Outcome<String> {
    match name {
        "id" => return Ok(content.id()?.map_or_default(|id| id.to_string())),
        "status" => return content.status(),
        "author" => {
            return Ok(match content.author()? {
                Some(author) => author.display_name()?,
                None => String::new(),
            });
        }
        "publishedAt" | "modifiedAt" | "createdAt" | "depublishedAt" => {
            return local_date(&content.date(name)?, None, locale, None);
        }
        "contenttype" => {
            let definition = content.definition()?.unwrap_or_default();
            return Ok(arr::text_of(&definition, "singular_name"));
        }
        _ => {}
    }
    if content.has_field(name)? {
        let field = content.field(name)?;
        if field.is_translatable()? {
            field.set_locale(locale)?;
        }
        return field.text();
    }
    if content.has_taxonomy_defined(name)? {
        let mut names = Vec::new();
        for taxonomy in content.taxonomies(Some(name))? {
            names.push(taxonomy.name()?);
        }
        return Ok(names.join(", "));
    }
    extra(content, name)
}

thread_local! {
    /// Whether a format is reading the extras of a record.
    static IN_EXTRAS: Cell<bool> = const { Cell::new(false) };
}

/// Sets [`IN_EXTRAS`] back.
struct ExtrasGuard;

impl Drop for ExtrasGuard {
    fn drop(&mut self) {
        IN_EXTRAS.set(false);
    }
}

/// An entry of the extras. These have formats too, which must not read the
/// extras again: `Recursion::detect()`.
fn extra(content: &Content, name: &str) -> Outcome<String> {
    if IN_EXTRAS.replace(true) {
        return Ok("(recursion)".to_owned());
    }
    let guard = ExtrasGuard;
    let extras = extras(content)?;
    drop(guard);
    Ok(match extras.get_bytes(name.as_bytes()) {
        Some(icon) if name == "icon" => format!("<i class='fas {}'></i>", arr::text(icon)),
        Some(value) => arr::text(value),
        None => "(unknown)".to_owned(),
    })
}

/// The title in `getExtras()`.
pub fn extra_title(content: &Content) -> Outcome<String> {
    any_title(content, 80)
}

/// The text for lists in `getExtras()`.
pub fn extra_list_format(content: &Content) -> Outcome<String> {
    let definition = content.definition()?.unwrap_or_default();
    let list_format = arr::isset(&definition, "list_format").map_or_else(
        || "[{contenttype} Nº {id} - {status}] {title}".to_owned(),
        arr::text,
    );
    formatted(content, &list_format, None)
}

/// `getExtras()`: what the API adds to a record. The links of the control
/// panel are only for a user who has signed in.
pub fn extras(content: &Content) -> Outcome<PhpArray> {
    let definition = content.definition()?.unwrap_or_default();
    let image = match image(content)? {
        Some(image) => image.values()?.into(),
        None => Value::Null,
    };
    let user_link = |kind| user_link(content, kind).map(or_null);
    let entries: [(&str, Value); 14] = [
        ("title", extra_title(content)?.into()),
        ("image", image),
        (
            "excerpt",
            excerpt_of(content, &ExcerptOptions::default())?.into(),
        ),
        ("listFormat", extra_list_format(content)?.into()),
        ("link", or_null(link(content, Address::Path, None)?)),
        ("editLink", user_link(UserLink::Edit)?),
        ("statusLink", user_link(UserLink::Status)?),
        ("deleteLink", user_link(UserLink::Delete)?),
        ("duplicateLink", user_link(UserLink::Duplicate)?),
        ("icon", content.content_type_icon()?.into()),
        ("name", arr::text_of(&definition, "name").into()),
        (
            "singular_name",
            arr::text_of(&definition, "singular_name").into(),
        ),
        ("feature", feature(content)?.into()),
        ("contentTypeOverviewLink", user_link(UserLink::Overview)?),
    ];
    let mut extras = PhpArray::new();
    for (name, value) in entries {
        if value.is_truthy() {
            extras.insert(name, value);
        }
    }
    Ok(extras)
}

fn or_null(text: Option<String>) -> Value {
    text.map_or(Value::Null, Value::from)
}

/// A link of the control panel to do something with a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserLink {
    /// `getEditLink()`.
    Edit,
    /// `getStatusLink()`.
    Status,
    /// `getDeleteLink()`.
    Delete,
    /// `getDuplicateLink()`.
    Duplicate,
    /// `getContentTypeOverviewLink()`.
    Overview,
}

impl UserLink {
    /// The permission, the route and the name of the token that protects it.
    const fn parts(self) -> (&'static str, &'static str, Option<&'static str>) {
        match self {
            Self::Edit => (permission::EDIT, "bolt_content_edit", None),
            Self::Status => (permission::VIEW, "bolt_content_status", Some("status")),
            Self::Delete => (permission::DELETE, "bolt_content_delete", Some("delete")),
            Self::Duplicate => (permission::CREATE, "bolt_content_duplicate", None),
            Self::Overview => (permission::VIEW, "bolt_content_overview", None),
        }
    }
}

/// The link, `None` for a visitor and for a user who may not do it.
pub fn user_link(content: &Content, kind: UserLink) -> Outcome<Option<String>> {
    let services = site::current()?.services()?;
    let (permission, route, token) = kind.parts();
    let Some(id) = content.id()? else {
        return Ok(None);
    };
    if services.user().is_none() || !services.is_granted(permission, &content.value())? {
        return Ok(None);
    }
    let mut parameters = if kind == UserLink::Overview {
        php_array!["contentType" => content.content_type_slug()?]
    } else {
        php_array!["id" => id]
    };
    if let Some(token) = token {
        let token = services
            .csrf()
            .get_token(token)
            .map_err(|error| Thrown::new(error.class_name(), error.message(), 0))?;
        parameters.insert("token", token.get_value().into());
    }
    let link = Link {
        route: route.to_owned(),
        parameters,
    };
    canonical::link(services.urls(), &services.request(), link).map(Some)
}

/// `getImage()`: the first image of a record.
pub fn image(content: &Content) -> Outcome<Option<Field>> {
    for field in content.fields()? {
        if let Some(image) = first_image(&field)? {
            return Ok(Some(image));
        }
    }
    Ok(None)
}

/// `findOneImage()`.
fn first_image(field: &Field) -> Outcome<Option<Field>> {
    if field.is(Role::MediaAware) && field.get("filename")?.is_truthy() {
        return Ok(Some(field.clone()));
    }
    if field.is(Role::List) {
        for child in field.values()?.values().filter_map(Field::of_value) {
            if let Some(image) = first_image(&child)? {
                return Ok(Some(image));
            }
        }
    }
    Ok(None)
}

/// The form of an excerpt.
#[derive(Clone, Debug)]
pub struct ExcerptOptions {
    /// The largest number of characters.
    pub length: i64,
    /// Whether the title is a part of it.
    pub with_title: bool,
    /// The words to show, such as those of a search.
    pub focus: Option<String>,
}

impl Default for ExcerptOptions {
    fn default() -> Self {
        Self {
            length: EXCERPT_LENGTH,
            with_title: false,
            focus: None,
        }
    }
}

/// `getExcerpt()` of a record.
pub fn excerpt_of(content: &Content, options: &ExcerptOptions) -> Outcome<String> {
    let text = match format_of(content, "excerpt_format")? {
        Some(format) => formatted(content, &format, request_locale()?.as_deref())?,
        None => text_of_fields(content, options)?,
    };
    Ok(excerpt(&text, options.length, options.focus.as_deref()))
}

/// `getFieldBasedExcerpt()`: the texts of the fields that are not the title.
fn text_of_fields(content: &Content, options: &ExcerptOptions) -> Outcome<String> {
    let mut parts = Vec::new();
    if options.with_title {
        let title = title(content, None, TITLE_LENGTH)?;
        parts.push(trim_text(&title, options.length));
    }
    let skipped = title_field_names(content)?;
    for field in content.fields()? {
        if field.is(Role::Excerptable) && !skipped.contains(&field.name()?) {
            parts.push(field.text()?);
        }
    }
    let mut text = String::new();
    for part in parts.iter().filter(|part| !part.is_empty()) {
        text.push_str(part);
        if !part.ends_with(['.', ',', '!', '?', '>']) {
            text.push('.');
        }
        text.push(' ');
    }
    let length = text.trim_end_matches(['.', ' ']).len();
    text.truncate(length);
    Ok(text)
}

/// `isSpecialpage()`: whether the setting `general/$setting` names the record.
pub fn is_special(content: &Content, setting: &str) -> Outcome<bool> {
    let setting = site::current()?.config().get(&format!("general/{setting}"));
    let names = [
        content.content_type_singular_slug()?,
        content.content_type_slug()?,
    ];
    for item in setting.as_ref().map_or_default(arr::cast).values() {
        let item = arr::text(item);
        let mut parts = item.split('/');
        let content_type = parts.next().unwrap_or_default();
        if !names.iter().any(|name| name == content_type) {
            continue;
        }
        let id_or_slug = parts.next();
        let definition = content.definition()?.unwrap_or_default();
        let has_none = matches!(id_or_slug, None | Some("" | "0"));
        if has_none && !arr::is_empty(&definition, "singleton") {
            return Ok(true);
        }
        let id = content.id()?.map_or_default(|id| id.to_string());
        if let Some(wanted) = id_or_slug
            && (wanted == id || wanted == content.slug(None)?.unwrap_or_default())
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `getSpecialFeature()`: `homepage`, `404`, `403`, `maintenance` or nothing.
pub fn feature(content: &Content) -> Outcome<&'static str> {
    for (setting, name) in SPECIAL {
        if is_special(content, setting)? {
            return Ok(name);
        }
    }
    Ok("")
}

/// `getCanonicalRouteAndParams()`.
fn route(content: &Content, locale: Option<&str>) -> Outcome<Link> {
    let locale = match locale.filter(|locale| !locale.is_empty()) {
        Some(locale) => locale.to_owned(),
        None => site::current()?.services()?.locale(),
    };
    let mut parameters = PhpArray::new();
    if is_special(content, "homepage")? {
        parameters.insert("_locale", locale.into());
        return Ok(Link {
            route: "homepage_locale".to_owned(),
            parameters,
        });
    }
    let definition = content.definition()?.unwrap_or_default();
    parameters.insert(
        "contentTypeSlug",
        content.content_type_singular_slug()?.into(),
    );
    parameters.insert(
        "slugOrId",
        content
            .slug(Some(&locale))?
            .map_or(Value::Null, Value::from),
    );
    parameters.insert("_locale", locale.into());
    Ok(Link {
        route: arr::text_of(&definition, "record_route"),
        parameters,
    })
}

/// `ContentExtension::getLink()`: `None` for a new record, and for one that
/// has no page.
pub fn link(content: &Content, address: Address, locale: Option<&str>) -> Outcome<Option<String>> {
    if content.id()?.is_none() {
        return Ok(None);
    }
    let definition = content.definition()?.unwrap_or_default();
    if !arr::is_empty(&definition, "viewless") && !is_special(content, "homepage")? {
        return Ok(None);
    }
    let services = site::current()?.services()?;
    let request = services.request();
    let route = route(content, locale)?;
    if address == Address::Canonical {
        let mut canonical = Canonical::default();
        canonical.set_link(services.urls(), &request, route)?;
        return canonical.get(services.urls(), &request, None);
    }
    canonical::link(services.urls(), &request, route).map(Some)
}

/// `setCanonicalPath()`: the page of the request shows this record.
pub fn set_canonical(content: &Content, locale: Option<&str>) -> Outcome<()> {
    let route = route(content, locale)?;
    site::current()?.services()?.set_canonical(route)
}

/// Whether both are the same record.
pub fn is_same(first: &Content, second: &Value) -> bool {
    Content::of_value(second).is_some_and(|second| first.is_same(&second))
}
