//! Port of `src/Twig/FieldExtension.php`, `src/Twig/RelatedExtension.php`,
//! `src/Utils/RelatedOptionsUtility.php` and `src/Utils/ListFormatHelper.php`:
//! the entries of the lists in the editor.

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::regex::Pcre;
use php2rs_compatibility_tools::value::{Key, PhpArray, Thrown, Value, ops};
use symfony_finder::Finder;
use twig::runtime::{Call, R};

use crate::entity::field::kinds::select;
use crate::entity::{Content, Entity, Field, Outcome};
use crate::presentation::formatted;
use crate::repository::{Pager, content};
use crate::routing::{Target, thrown};
use crate::site;
use crate::storage::{ContentQuery, Found, Scope};
use crate::support::arr;
use crate::support::collection::{COLLECTION, Collection, unwrap};
use crate::twig::{Arguments, or_null};

/// The templates that a field offers without a setting `filter`.
const TEMPLATES: &str = r"/^[^_]*\.twig$/";
/// The number of records in a list without a setting `limit`.
const MOST_CHOICES: i64 = 200;
/// The number of records in a list for a relation.
const MOST_RELATED: i64 = 1000;

fn collection(options: PhpArray) -> Value {
    Collection::value(COLLECTION, options)
}

/// The setting `general/maximum_listing_select`.
fn most_records(default: i64) -> Outcome<i64> {
    let setting = site::current()?
        .config()
        .get("general/maximum_listing_select");
    Ok(setting.as_ref().map_or(default, ops::to_int))
}

/// Whether `general/caching/list_format` is on: the texts of the records are
/// then in the database.
fn has_stored_formats() -> Outcome<bool> {
    let site = site::current()?;
    Ok(site.config().is_on("general/caching/list_format"))
}

/// The address of the editor of a record.
fn edit_url(record: &Content) -> Outcome<String> {
    let parameters = php_array!["id" => or_null(record.id()?)];
    let services = site::current()?.services()?;
    let url = services
        .urls()
        .generate("bolt_content_edit", parameters, Target::Path);
    url.map_err(|error| thrown(&error))
}

/// `selectOptionsUrl()`: where a script gets the options.
pub fn options_url(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let field = Field::of_value(Arguments(arguments).value(0));
    let definition = match field {
        Some(field) => field.definition()?,
        None => PhpArray::new(),
    };
    let text = |name: &str| {
        let value = definition.get_bytes(name.as_bytes()).cloned();
        value.unwrap_or_else(|| "".into())
    };
    let parameters = php_array![
        "name" => text("name"),
        "values" => definition.get_bytes(b"values").cloned().unwrap_or_default(),
        "limit" => text("limit"),
        "order" => text("order"),
    ];
    let services = site::current()?.services()?;
    let url = services
        .urls()
        .generate("bolt_async_select_options", parameters, Target::Path);
    Ok(url.map_err(|error| thrown(&error))?.into())
}

/// `selectOptions()`: the options of a field of the type `select`.
pub fn options(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let field = Field::of_value(Arguments(arguments).value(0));
    let Some(field) = field.filter(|field| field.kind().name() == "select") else {
        return Ok(collection(PhpArray::new()));
    };
    let mut options = PhpArray::new();
    if field.allows_empty()? {
        let empty = php_array!["key" => "", "value" => "", "selected" => false];
        let _ = options.push(empty.into());
    }
    match unwrap(&select::options(&field)?) {
        Value::Array(values) => {
            let chosen = field.values()?;
            for (key, value) in &values {
                let key = key.to_value();
                let option = php_array![
                    "key" => key.clone(),
                    "value" => value.clone(),
                    "selected" => chosen.values().any(|chosen| *chosen == key),
                ];
                let _ = options.push(option.into());
            }
        }
        _ => {
            for option in records_to_choose(&field)?.values() {
                let _ = options.push(option.clone());
            }
        }
    }
    Ok(collection(options))
}

/// `selectOptionsContentType()`: the records for a setting such as
/// `entries/{title}`.
fn records_to_choose(field: &Field) -> Outcome<PhpArray> {
    let definition = field.definition()?;
    let setting = arr::text_of(&definition, "values");
    let mut parts = setting.split('/');
    let content_type = parts.next().unwrap_or_default();
    let format = parts.next().unwrap_or_default();
    let limit = if arr::is_empty(&definition, "limit") {
        most_records(MOST_CHOICES)?
    } else {
        ops::to_int(definition.get_bytes(b"limit").unwrap_or(&Value::Null))
    };
    let parameters = php_array!["limit" => limit, "order" => arr::text_of(&definition, "order")];
    options_of_type(content_type, &parameters, field, format)
}

/// `selectOptionsHelper()`: the records of a content type as options.
pub fn options_of_type(
    content_type: &str,
    parameters: &PhpArray,
    field: &Field,
    format: &str,
) -> Outcome<PhpArray> {
    let services = site::current()?.services()?;
    if has_stored_formats()? {
        let types: Vec<String> = content_type
            .trim_start_matches('(')
            .trim_end_matches(')')
            .split(',')
            .map(str::to_owned)
            .collect();
        let order = arr::text_of(parameters, "order");
        let limit = ops::to_int(parameters.get_bytes(b"limit").unwrap_or(&Value::Null));
        return content::stored_formats(services.manager(), &types, &order, limit);
    }
    let query = ContentQuery::new(services.manager(), content_type, parameters, Scope::All)?;
    let Found::Many(pager) = query.fetch()? else {
        return Ok(PhpArray::new());
    };
    let definition = field.definition()?;
    let key_format = (arr::text_of(&definition, "mode") == "format")
        .then(|| arr::text_of(&definition, "format"));
    let has_link = !arr::is_empty(&definition, "link_to_record");
    let mut options = Vec::new();
    for record in pager.entities::<Content>() {
        let key = match &key_format {
            Some(format) => formatted(&record, format, None)?.into(),
            None => or_null(record.id()?),
        };
        options.push(option(&record, key, format, has_link)?);
    }
    Ok(PhpArray::list(options))
}

/// A record as an option.
fn option(record: &Content, key: Value, format: &str, has_link: bool) -> Outcome<Value> {
    let mut option = php_array!["key" => key, "value" => formatted(record, format, None)?];
    if has_link {
        option.insert("link_to_record_url", edit_url(record)?.into());
    }
    Ok(option.into())
}

/// `getRelatedOptions()`: the records that a record can have a relation with.
pub fn related(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let slug = arguments.text(1)?;
    let site = site::current()?;
    let most = most_records(MOST_RELATED)?;
    let Some(definition) = site.config().content_type(&slug) else {
        return Err(Thrown::new("RuntimeException", "Content type not found", 0).into());
    };
    let order = arguments.optional_text(2)?;
    let order = order
        .filter(|order| !matches!(order.as_str(), "" | "0"))
        .map_or_else(
            || definition.get_bytes(b"order").cloned().unwrap_or_default(),
            Value::from,
        );
    let services = site.services()?;
    if has_stored_formats()? {
        let types = [arr::text_of(definition, "slug")];
        let order = arr::text(&order);
        let options = content::stored_formats(services.manager(), &types, &order, most)?;
        return Ok(collection(options));
    }
    let parameters = php_array!["order" => order];
    let query = ContentQuery::new(services.manager(), &slug, &parameters, Scope::All)?;
    let records = match query.fetch_page(1, most)? {
        Found::Many(pager) => pager,
        Found::One(_) => Pager::empty(),
    };
    let from = arguments.array(0);
    let relations = arr::isset(&from, "relations").map_or_default(arr::cast);
    let relation = arr::isset(&relations, &slug).map_or_default(arr::cast);
    let has_link = !arr::is_empty(&relation, "link_to_record");
    let format = arguments.text(3)?;
    let mut options = PhpArray::new();
    let settings = php_array![
        "required" => arguments.value(4).clone(),
        "allow_empty" => arguments.value(5).clone(),
    ];
    if Field::definition_allows_empty(&settings) {
        options.insert(0, php_array!["key" => "", "value" => ""].into());
    }
    // In PHP too, the first record takes the place of the empty option.
    for (index, record) in records.entities::<Content>().into_iter().enumerate() {
        let option = option(&record, or_null(record.id()?), &format, has_link)?;
        options.insert(Key::Int(i64::try_from(index).unwrap_or(i64::MAX)), option);
    }
    Ok(collection(options))
}

/// `getListTemplates()`: the templates of the theme that a field offers.
pub fn templates(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let Some(field) = Field::of_value(Arguments(arguments).value(0)) else {
        return Ok(collection(PhpArray::new()));
    };
    let mut options = Vec::new();
    if field.allows_empty()? {
        let value = "(choose a template)";
        options.push(php_array!["key" => "", "value" => value, "selected" => false].into());
    }
    let mut current = field
        .values()?
        .first()
        .map_or(Value::Bool(false), |(_, value)| value.clone());
    for name in template_names(&field.definition()?)? {
        if current == Value::from(name.as_str()) {
            current = Value::Bool(false);
        }
        options.push(php_array!["key" => name.as_str(), "value" => name.as_str()].into());
    }
    if current != Value::Bool(false) {
        let value = format!("{} (file seems to be missing)", arr::text(&current));
        options.push(php_array!["key" => current, "value" => value].into());
    }
    Ok(collection(PhpArray::list(options)))
}

/// The pattern in a setting: with or without its delimiters.
fn template_pattern(filter: &str) -> Option<Pcre> {
    [filter, &format!("/{filter}/"), TEMPLATES]
        .into_iter()
        .find_map(|pattern| Pcre::new(pattern.as_bytes()).ok())
}

/// The files of the theme that the settings `filter` and `path` permit.
fn template_names(definition: &PhpArray) -> Outcome<Vec<String>> {
    let site = site::current()?;
    let below = site.config().text("theme/template_directory");
    let folder = site.config().paths().resolve_below("theme", &[&below]);
    let folder = folder.map_err(|error| Thrown::new("Exception", error.to_string(), 0))?;
    let filter = arr::isset(definition, "filter").map_or_else(|| TEMPLATES.to_owned(), arr::text);
    let pattern = template_pattern(&filter);
    let paths = arr::isset(definition, "path").map_or_default(arr::cast);
    let paths: Vec<String> = paths.values().map(arr::text).collect();
    let failed = |error: symfony_finder::Error| {
        Thrown::new("RuntimeException", error.to_string(), 0)
    };
    let mut finder = Finder::create();
    finder.files().path(paths).sort_by_name(false);
    finder.r#in(folder.as_str()).map_err(failed)?;
    let mut names = Vec::new();
    for file in finder.get_iterator().map_err(failed)? {
        let file = file.map_err(failed)?;
        let name = file.get_relative_pathname();
        let is_offered = pattern
            .as_ref()
            .is_some_and(|pattern| pattern.is_match(name).unwrap_or(false));
        if is_offered {
            names.push(String::from_utf8_lossy(name).into_owned());
        }
    }
    Ok(names)
}
