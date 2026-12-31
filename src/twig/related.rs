//! Port of `src/Twig/RelatedExtension.php`: the records that have a relation
//! with a record.

use php2rs_compatibility_tools::value::{PhpArray, Value};
use twig::runtime::{Call, R};

use crate::entity::{Content, Entity, Outcome, Relation, status};
use crate::repository::relation::{Direction, Visibility, first_of_content, of_content};
use crate::site;
use crate::support::arr;
use crate::support::collection::{COLLECTION, Collection};
use crate::twig::{Arguments, or_null, warn};

/// `checkforContent()`.
fn content(call: &Call<'_>, arguments: &Arguments, keyword: &str) -> R<Option<Content>> {
    let content = arguments.content(0);
    if content.is_none() {
        warn(
            call,
            &format!("Incorrect usage of `{keyword}`-filter or function"),
            &format!("The `{keyword}`-filter or function can only be applied to a single Record."),
        )?;
    }
    Ok(content)
}

/// `$bidirectional`: a switch or the name of a direction.
fn direction(value: &Value) -> Direction {
    match value {
        Value::Bool(true) => Direction::Both,
        Value::Bool(false) => Direction::To,
        value => match arr::text(value).as_str() {
            "from" => Direction::From,
            "to" => Direction::To,
            _ => Direction::Both,
        },
    }
}

/// The preview of a record that is not public also has relations that are
/// not public.
fn visibility(content: &Content, only_published: bool) -> Outcome<Visibility> {
    let is_published = content.status()? == status::PUBLISHED;
    Ok(if only_published && is_published {
        Visibility::Published
    } else {
        Visibility::All
    })
}

/// `extractContentFromRelation()`: the other record.
fn other(relation: &Relation, source: &Content) -> Outcome<Option<Content>> {
    let ends = [relation.source()?, relation.target()?];
    let id = source.id()?;
    let is_source = |end: &Option<Content>| match end {
        Some(end) => end.id().map(|end| end == id),
        None => Ok(false),
    };
    let [from, to] = ends;
    Ok(if is_source(&from)? {
        to
    } else if is_source(&to)? {
        from
    } else {
        None
    })
}

/// The records with a relation, in the order of the relations.
fn related(
    content: &Content,
    name: Option<&str>,
    arguments: &Arguments,
    first: usize,
) -> Outcome<Vec<Content>> {
    let limit = (!arguments.value(first + 1).is_null()).then(|| arguments.int(first + 1));
    let services = site::current()?.services()?;
    let relations = of_content(
        services.manager(),
        content,
        name,
        limit,
        visibility(content, arguments.is_on(first + 2))?,
        direction(arguments.value(first)),
    )?;
    let mut records = Vec::new();
    for relation in relations {
        records.extend(other(&relation, content)?);
    }
    Ok(records)
}

/// `getRelatedContent()`.
pub fn all(call: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let Some(content) = content(call, &arguments, "related")? else {
        return Ok(PhpArray::new().into());
    };
    let name = arguments.optional_text(1)?;
    let records = related(&content, name.as_deref(), &arguments, 2)?;
    Ok(PhpArray::list(records.iter().map(Entity::value)).into())
}

/// `getRelatedContentByType()`: the records in groups by content type.
pub fn by_type(call: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let mut groups = PhpArray::new();
    if let Some(content) = content(call, &arguments, "related_by_type")? {
        for record in related(&content, None, &arguments, 1)? {
            let slug = record.content_type_slug()?;
            let mut group = arr::isset(&groups, &slug).map_or_default(arr::cast);
            let _ = group.push(record.value());
            groups.insert(slug, group.into());
        }
    }
    Ok(groups.into())
}

/// `getFirstRelatedContent()`.
pub fn first(call: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let Some(content) = content(call, &arguments, "related_first")? else {
        return Ok(Value::Null);
    };
    let name = arguments.optional_text(1)?;
    let visibility = if arguments.is_on(2) {
        Visibility::Published
    } else {
        Visibility::All
    };
    let services = site::current()?.services()?;
    let relation = first_of_content(services.manager(), &content, name.as_deref(), visibility)?;
    let record = match relation {
        Some(relation) => other(&relation, &content)?,
        None => None,
    };
    Ok(or_null(record.map(|record| record.value())))
}

/// `getRelatedValues()`: the numbers of the records of one content type.
pub fn values(call: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let mut ids = Vec::new();
    if let Some(content) = content(call, &arguments, "related_values")? {
        let name = arguments.text(1)?;
        let services = site::current()?.services()?;
        let relations = of_content(
            services.manager(),
            &content,
            Some(&name),
            None,
            Visibility::All,
            Direction::Both,
        )?;
        for relation in relations {
            if let Some(record) = other(&relation, &content)? {
                ids.push(or_null(record.id()?));
            }
        }
    }
    Ok(Collection::value(COLLECTION, PhpArray::list(ids)))
}
