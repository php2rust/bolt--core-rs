//! Port of `src/Configuration/Parser/ContentTypesParser.php`.

use php2rs_compatibility_tools::value::{Key, PhpArray, Value};

use crate::configuration::parser::Files;
use crate::configuration::parser::field::{FieldParser, field_defaults};
use crate::error::ConfigurationError;
use crate::support::{arr, str};

/// The states of a record, as `Statuses::all()` lists them.
const STATUSES: [&str; 4] = ["published", "held", "timed", "draft"];

/// The names of an order that have another spelling, replaced one after the
/// other.
const ORDER_NAMES: [(&str, &str); 11] = [
    ("created", "createdAt"),
    ("createdat", "createdAt"),
    ("datechanged", "modifiedAt"),
    ("datecreated", "createdAt"),
    ("datepublish", "publishedAt"),
    ("modified", "modifiedAt"),
    ("modifiedat", "modifiedAt"),
    ("published", "publishedAt"),
    ("publishedat", "publishedAt"),
    ("Atat", "At"),
    ("AtAt", "At"),
];

/// `parse()`: the file `contenttypes.yaml`. `locales` has the locales of the
/// site with `|` between them.
pub fn parse(
    files: &mut Files,
    general: &PhpArray,
    default_locale: &str,
    locales: &str,
) -> Result<PhpArray, ConfigurationError> {
    let parser = ContentTypesParser {
        fields: FieldParser {
            general,
            default_locale,
            defaults: field_defaults()?,
        },
        locales: locales.split('|').filter(|name| !name.is_empty()).collect(),
    };
    let mut content_types = PhpArray::new();
    for (key, content_type) in &files.read("contenttypes.yaml")? {
        let key = arr::key_text(key);
        if let Value::Array(content_type) = content_type
            && !key.starts_with("__")
        {
            let content_type = parser.parse(&key, content_type.clone())?;
            let slug = arr::text_of(&content_type, "slug");
            content_types.insert(Key::from(slug), content_type.into());
        }
    }
    Ok(content_types)
}

struct ContentTypesParser<'a> {
    fields: FieldParser<'a>,
    locales: Vec<&'a str>,
}

impl ContentTypesParser<'_> {
    /// `parseContentType()`.
    fn parse(&self, key: &str, mut content: PhpArray) -> Result<PhpArray, ConfigurationError> {
        check(key, &content)?;
        parse_names(key, &mut content);
        parse_settings(&mut content);
        self.parse_listing(&mut content);
        self.parse_locales(&mut content)?;

        let fields = arr::isset(&content, "fields").map(arr::cast);
        let (fields, groups) = self.fields.parse_all(fields.unwrap_or_default())?;
        let uses = arr::get(&fields, "slug/uses").map_or_default(arr::cast);
        let order = parse_order(&content, &fields);
        content.insert("fields", fields.into());
        content.insert("groups", groups.into());
        content.insert("order", order.into());
        // The old name of `order`.
        content.remove(&Key::from("sort"));
        let title_format = format!("{{{}}}", arr::implode("} {", &uses));
        arr::set_default(&mut content, "title_format", title_format);
        arr::set_default(
            &mut content,
            "list_format",
            "[{contenttype} Nº {id} - {status}] {title}",
        );
        parse_connections(&mut content);
        Ok(content)
    }

    fn parse_listing(&self, content: &mut PhpArray) {
        let is_singleton = !arr::is_empty(content, "singleton");
        for name in ["listing_records", "records_per_page"] {
            if is_singleton {
                content.insert(name, 1.into());
            } else {
                let general = arr::isset(self.fields.general, name);
                arr::set_default(content, name, general.cloned().unwrap_or_default());
            }
        }
    }

    fn parse_locales(&self, content: &mut PhpArray) -> Result<(), ConfigurationError> {
        let locales = arr::isset(content, "locales").map_or_default(arr::cast);
        let forbidden: Vec<_> = locales
            .values()
            .map(arr::text)
            .filter(|locale| !self.locales.contains(&locale.as_str()))
            .collect();
        if !self.locales.is_empty() && !forbidden.is_empty() {
            return Err(ConfigurationError::invalid(format!(
                "The <code>{}</code> locale was requested, but permitted locales are <code>{}</code>. Please check your services.yaml app_locales setting.",
                forbidden.join(", "),
                self.locales.join(", ")
            )));
        }
        content.insert("locales", locales.into());
        Ok(())
    }
}

/// The errors for a content type without a name or without fields.
fn check(key: &str, content: &PhpArray) -> Result<(), ConfigurationError> {
    let has = |name| arr::isset(content, name).is_some();
    let missing = if !has("name") && !has("slug") {
        "neither 'name' nor 'slug' is set"
    } else if !has("singular_name") && !has("singular_slug") {
        "neither 'singular_name' nor 'singular_slug' is set"
    } else if !has("fields") {
        // A content type without fields makes no sense.
        "no 'fields' are set"
    } else {
        return Ok(());
    };
    Err(ConfigurationError::invalid(format!(
        "In content type <code>{key}</code>, {missing}. Please edit <code>contenttypes.yaml</code>, and correct this."
    )))
}

fn parse_names(key: &str, content: &mut PhpArray) {
    content.insert("inferred_slug", Value::Null);
    if arr::isset(content, "slug").is_none() {
        let slug = str::slug(&arr::text_of(content, "name"));
        content.insert("slug", slug.as_str().into());
        if slug != key {
            let inferred = PhpArray::list([slug.into(), Value::from(key)]);
            content.insert("inferred_slug", inferred.into());
        }
    }
    let name = str::humanize(&arr::text_of(content, "slug"));
    arr::set_default(content, "name", name);
    let slug = str::slug(&arr::text_of(content, "singular_name"));
    arr::set_default(content, "singular_slug", slug);
    let name = str::humanize(&arr::text_of(content, "singular_slug"));
    arr::set_default(content, "singular_name", name);
}

fn parse_settings(content: &mut PhpArray) {
    arr::set_default(content, "show_on_dashboard", true);
    arr::set_default(content, "show_in_menu", true);
    if !STATUSES.contains(&arr::text_of(content, "default_status").as_str()) {
        content.insert("default_status", "published".into());
    }
    arr::set_default(content, "viewless", false);
    let viewless = arr::isset(content, "viewless").cloned().unwrap_or_default();
    let is_viewless = viewless.is_truthy();
    arr::set_default(content, "viewless_listing", viewless);
    arr::set_default(content, "searchable", !is_viewless);
    // There is no page to show for a result of the search.
    if is_viewless {
        content.insert("searchable", false.into());
    }
    for (name, default) in [("icon_one", "fa-file"), ("icon_many", "fa-copy")] {
        let icon = arr::isset(content, name).map(|icon| arr::text(icon).replace("fa:", "fa-"));
        content.insert(name, icon.unwrap_or_else(|| default.to_owned()).into());
    }
    arr::set_default(content, "allow_numeric_slugs", false);
    arr::set_default(content, "singleton", false);
    let template = format!("{}.twig", arr::text_of(content, "singular_slug"));
    arr::set_default(content, "record_template", template);
    let template = format!("{}.twig", arr::text_of(content, "slug"));
    arr::set_default(content, "listing_template", template);
    let has_locales = arr::isset(content, "locales").is_some();
    let route = if has_locales {
        "record_locale"
    } else {
        "record"
    };
    arr::set_default(content, "record_route", route);
}

/// The taxonomies and the relations, with a group for them in the editor.
fn parse_connections(content: &mut PhpArray) {
    let taxonomy = arr::isset(content, "taxonomy").map_or_default(arr::cast);
    let relations = match arr::isset(content, "relations") {
        Some(Value::Array(relations)) => parse_relations(relations),
        _ => PhpArray::new(),
    };
    if (!relations.is_empty() || !taxonomy.is_empty())
        && let Some(Value::Array(groups)) = arr::isset(content, "groups")
    {
        let mut groups = groups.clone();
        if groups.push("Relations".into()).is_ok() {
            content.insert("groups", groups.into());
        }
    }
    content.insert("taxonomy", taxonomy.into());
    content.insert("relations", relations.into());
}

/// The relations with the slug of the content type as the key.
fn parse_relations(relations: &PhpArray) -> PhpArray {
    let mut parsed = relations.clone();
    for (key, relation) in relations {
        let mut relation = arr::cast(relation);
        arr::set_default(&mut relation, "required", false);
        let name = arr::key_text(key);
        let slug = str::slug(&name);
        if name == slug {
            parsed.insert(key.clone(), relation.into());
        } else {
            parsed.insert(Key::from(slug), relation.into());
            parsed.remove(key);
        }
    }
    parsed
}

/// `determineOrder()`: the order of the records of a list.
fn parse_order(content: &PhpArray, fields: &PhpArray) -> String {
    let order = arr::isset(content, "order").or_else(|| arr::isset(content, "sort"));
    let order = match order {
        Some(Value::Array(order)) => arr::implode(",", order),
        Some(order) => arr::text(order),
        None => "-createdAt".to_owned(),
    };
    let order = ORDER_NAMES
        .iter()
        .fold(order, |order, (name, new)| order.replace(name, new));
    let name = order.trim_matches('-');
    let is_known = matches!(name, "createdAt" | "modifiedAt" | "publishedAt" | "id")
        || fields.keys().any(|key| arr::key_text(key) == name);
    if is_known {
        order
    } else {
        "-createdAt".to_owned()
    }
}
