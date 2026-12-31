//! Port of `src/Twig/ContentExtension.php` and `UserExtension.php`: the
//! functions for one record.

use php2rs_compatibility_tools::value::json::EncodeFailure;
use php2rs_compatibility_tools::value::{Key, PhpArray, Thrown, Value, json};
use twig::runtime::{Call, Markup, R, iteration};

use crate::entity::{Content, Entity, Field, Taxonomy, status};
use crate::excerpt::excerpt as short;
use crate::presentation::{self, Address, ExcerptOptions, UserLink};
use crate::repository::content::{self, Neighbour};
use crate::repository::user::by_columns;
use crate::routing::{Target, thrown};
use crate::serialiser::{self, Options};
use crate::site;
use crate::storage::{ContentQuery, Found, Scope};
use crate::support::arr;
use crate::support::collection::{COLLECTION, Collection};
use crate::twig::{Arguments, or_null, warn};

const NO_CONTENT: &str = "<mark>No content given</mark>";

/// `getTitle()`.
pub fn title(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let Some(content) = arguments.content(0) else {
        let given = arguments.optional_text(0)?;
        return Ok(given.unwrap_or_else(|| NO_CONTENT.to_owned()).into());
    };
    let locale = arguments.optional_text(1)?;
    let title = presentation::title(&content, locale.as_deref(), arguments.int(2))?;
    Ok(title.into())
}

/// `getTitleFieldsNames()`.
pub fn title_field_names(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let names = match Arguments(arguments).content(0) {
        Some(content) => presentation::title_field_names(&content)?,
        None => Vec::new(),
    };
    Ok(PhpArray::list(names.into_iter().map(Value::from)).into())
}

/// `getImage()`: the field, or only its values.
pub fn image(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let Some(content) = arguments.content(0) else {
        return Ok(Value::Null);
    };
    Ok(match presentation::image(&content)? {
        Some(image) if arguments.is_on(1) => image.values()?.into(),
        Some(image) => image.value(),
        None => Value::Null,
    })
}

/// `getExcerpt()`: of a record or of a text.
pub fn excerpt(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let options = ExcerptOptions {
        length: arguments.int(1),
        with_title: arguments.is_on(2),
        focus: arguments.optional_text(3)?,
    };
    if let Some(content) = arguments.content(0) {
        let text = presentation::excerpt_of(&content, &options)?;
        return Ok(if arguments.is_on(4) {
            format!("<p>{text}</p>").into()
        } else {
            text.into()
        });
    }
    let value = arguments.value(0);
    let is_text =
        matches!(value, Value::String(_)) || Markup::is(value) || Field::of_value(value).is_some();
    if !is_text {
        return Ok(NO_CONTENT.into());
    }
    let text = short(
        &arguments.text(0)?,
        options.length,
        options.focus.as_deref(),
    );
    Ok(text.into())
}

/// `getPreviousContent()`.
pub fn previous(_: &Call<'_>, arguments: Vec<Value>) -> R {
    neighbour(&Arguments(arguments), Neighbour::Previous)
}

/// `getNextContent()`.
pub fn next(_: &Call<'_>, arguments: Vec<Value>) -> R {
    neighbour(&Arguments(arguments), Neighbour::Next)
}

/// `getAdjacentContent()`.
fn neighbour(arguments: &Arguments, neighbour: Neighbour) -> R {
    let Some(content) = arguments.content(0) else {
        return Ok(Value::Null);
    };
    let column = arguments.text(1)?;
    let value = match column.as_str() {
        "id" => or_null(content.id()?),
        "createdAt" | "publishedAt" | "depublishedAt" | "modifiedAt" => content.date(&column)?,
        _ => {
            let message = "Ordering content by this column is not yet implemented";
            return Err(Thrown::new("RuntimeException", message, 0).into());
        }
    };
    let content_type = if arguments.is_on(2) {
        Some(content.content_type()?)
    } else {
        None
    };
    let services = site::current()?.services()?;
    let found = content::adjacent(
        services.manager(),
        &column,
        neighbour,
        value,
        content_type.as_deref(),
    )?;
    Ok(or_null(found.map(|content| content.value())))
}

/// `getLink()`: of a record or of a taxonomy.
pub fn link(_call: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    if let Some(content) = arguments.content(0) {
        let address = if arguments.is_on(1) {
            Address::Canonical
        } else {
            Address::Path
        };
        let locale = arguments.optional_text(2)?;
        let link = presentation::link(&content, address, locale.as_deref())?;
        return Ok(or_null(link));
    }
    if let Some(taxonomy) = Taxonomy::of_value(arguments.value(0)) {
        let mut parameters = PhpArray::new();
        parameters.insert("taxonomyslug", taxonomy.taxonomy_singular_slug()?.into());
        parameters.insert("slug", taxonomy.slug()?.into());
        let services = site::current()?.services()?;
        let link = services
            .urls()
            .generate("taxonomy", parameters, Target::Path)
            .map_err(|error| thrown(&error))?;
        return Ok(link.into());
    }
    let body = format!(
        "You have called the <code>|link</code> filter with a parameter of type '{}', but \
         <code>|link</code> accepts record (Content) or taxonomy.",
        arguments.value(0).gettype()
    );
    warn("Incorrect use of <code>|link</code> filter", &body)
}

/// `getEditLink()`: `null` for a visitor.
pub fn edit_link(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let link = match Arguments(arguments).content(0) {
        Some(content) => presentation::user_link(&content, UserLink::Edit)?,
        None => None,
    };
    Ok(or_null(link))
}

/// `normalizeRecords()`: the array of a record, or those of a list.
fn normalized(call: &Call<'_>, records: &Value, options: &Options) -> R {
    if let Some(content) = Content::of_value(records) {
        return Ok(serialiser::record(&content, options)?);
    }
    let mut rows = PhpArray::new();
    for (key, record) in iteration::pairs(call.env, records)? {
        if let Some(content) = Content::of_value(&record) {
            rows.insert(
                Key::from_value(&key).unwrap_or(Key::Int(0)),
                serialiser::record(&content, options)?,
            );
        }
    }
    Ok(rows.into())
}

/// `normalizeRecords()`.
pub fn normalize(call: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let options = Options {
        with_definition: true,
        locale: arguments.text(1)?,
    };
    normalized(call, arguments.value(0), &options)
}

/// What `Json::json_encode()` throws.
fn encode_failure(failure: EncodeFailure) -> Thrown {
    match failure {
        EncodeFailure::Json { error, .. } => {
            Thrown::new("JsonException", error.message(), error.code())
        }
        EncodeFailure::Thrown(thrown) => thrown,
    }
}

/// `jsonRecords()`.
pub fn json(call: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let options = Options {
        with_definition: arguments.is_on(1),
        locale: arguments.text(3)?,
    };
    let records = normalized(call, arguments.value(0), &options)?;
    let encoded = json::encode(&records, arguments.int(2), 512);
    Ok(encoded
        .map_err(encode_failure)?
        .json
        .unwrap_or_default()
        .into())
}

/// `getTaxonomies()`: the taxonomies of a record by their types.
pub fn taxonomies(_call: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let mut groups = PhpArray::new();
    let Some(content) = arguments.content(0) else {
        let body = format!(
            "You have called the <code>|taxonomies</code> filter with a parameter of type '{}', \
             but <code>|taxonomies</code> accepts record (Content).",
            arguments.value(0).gettype()
        );
        warn("Incorrect use of <code>|taxonomies</code> filter", &body)?;
        return Ok(Collection::value(COLLECTION, groups));
    };
    let definition = content.definition()?.unwrap_or_default();
    if let Some(Value::Array(kinds)) = arr::isset(&definition, "taxonomy") {
        for kind in kinds.values() {
            groups.insert(arr::text(kind), PhpArray::new().into());
        }
    }
    for taxonomy in content.taxonomies(None)? {
        let kind = taxonomy.kind()?;
        let mut group = arr::isset(&groups, &kind).map_or_default(arr::cast);
        group.insert(taxonomy.slug()?, taxonomy.value());
        groups.insert(kind, group.into());
    }
    Ok(Collection::value(COLLECTION, groups))
}

/// `icon()`.
pub fn icon(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let icon = match arguments.content(0) {
        Some(content) => content.content_type_icon()?,
        None => arguments.text(1)?,
    };
    let icon = icon.replace("fa-", "");
    Ok(format!("<i class='fas mr-2 fa-{icon}'></i>").into())
}

/// `hasPath()`: whether a query such as `page/about` finds the record.
pub fn has_path(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let Some(content) = arguments.content(0) else {
        return Ok(Value::Bool(false));
    };
    let path = arguments.text(1)?;
    let services = site::current()?.services()?;
    let found = ContentQuery::new(services.manager(), &path, &PhpArray::new(), Scope::All)
        .and_then(ContentQuery::fetch);
    let first = match found {
        Ok(Found::One(found)) => found,
        Ok(Found::Many(pager)) => pager.entities::<Content>().into_iter().next(),
        // PHP takes each error as "no".
        Err(_) => None,
    };
    Ok(Value::Bool(
        first.is_some_and(|first| first.is_same(&content)),
    ))
}

/// `statusOptions()`: the entries of a list to choose a status.
pub fn status_options(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let current = match Arguments(arguments).content(0) {
        Some(content) => content.status()?,
        None => String::new(),
    };
    let services = site::current()?.services()?;
    let mut options = Vec::new();
    for status in status::ALL {
        let id = format!("status.{status}");
        let label =
            services
                .translator()
                .trans(Some(id.as_bytes()), &PhpArray::new(), None, None)?;
        let mut option = PhpArray::new();
        option.insert("key", status.into());
        option.insert("value", Value::String(label));
        option.insert("selected", Value::Bool(status == current));
        options.push(option.into());
    }
    Ok(PhpArray::list(options).into())
}

/// `getSpecialFeature()`.
pub fn feature(_: &Call<'_>, arguments: Vec<Value>) -> R {
    Ok(match Arguments(arguments).content(0) {
        Some(content) => presentation::feature(&content)?.into(),
        None => "".into(),
    })
}

/// `record()`: the record with a number.
pub fn by_id(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let services = site::current()?.services()?;
    let found = content::by_id(services.manager(), Arguments(arguments).int(0))?;
    Ok(or_null(found.map(|content| content.value())))
}

/// `getUser()`: a user by a name, a number, a display name or an address.
pub fn user(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let values = ["username", "id", "displayName", "email"]
        .into_iter()
        .enumerate()
        .map(|(index, column)| (column, arguments.value(index).clone()))
        .filter(|(_, value)| !value.is_null())
        .collect();
    let services = site::current()?.services()?;
    let Some(user) = by_columns(services.manager(), values)? else {
        return Ok(Value::Null);
    };
    user.write("password", "")?;
    Ok(user.value())
}
