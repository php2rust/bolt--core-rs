//! Port of `src/Twig/ArrayExtension.php` and of the pager of
//! `ContentExtension.php`.

use std::cmp::Ordering;

use php2rs_compatibility_tools::value::dateparse::strtotime;
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpObject, Thrown, Value, clock, ops};
use php2rs_doctrine_orm::persistent_collection;
use twig::runtime::{Call, Context, R, core, iteration};

use crate::entity::{Content, Entity, Outcome};
use crate::locale::html_lang;
use crate::presentation::formatted;
use crate::repository::Pager;
use crate::site;
use crate::support::arr;
use crate::support::collection::Collection;
use crate::twig::{Arguments, render};

/// The properties of a Doctrine collection. Bolt casts a collection to an array
/// and so counts these, not its elements: `|length` is 9 for a collection from
/// the database and 1 for another one.
fn properties_of_collection(object: &dyn PhpObject) -> Option<&'static [&'static str]> {
    if object.instance_of(persistent_collection::CLASS) {
        Some(&[
            "initialized",
            "collection",
            "snapshot",
            "owner",
            "association",
            "backRefFieldName",
            "isDirty",
            "em",
            "typeClass",
        ])
    } else if object.instance_of("Doctrine\\Common\\Collections\\ArrayCollection") {
        Some(&["elements"])
    } else {
        None
    }
}

/// `getArray()`: a page of results or another list as an array.
fn array(call: &Call<'_>, value: &Value) -> R {
    let Value::Object(object) = value else {
        return Ok(value.clone());
    };
    if let Some(pager) = object.downcast_ref::<Pager>() {
        return Ok(pager.items().clone().into());
    }
    if let Some(collection) = object.downcast_ref::<Collection>() {
        // `(array) $collection` gives the two properties of the object, not
        // its items. So `|length` is 2 for each collection.
        let mut properties = PhpArray::new();
        properties.insert("\0*\0items", collection.items().into());
        properties.insert("\0*\0escapeWhenCastingToString", false.into());
        return Ok(properties.into());
    }
    if let Some(names) = properties_of_collection(&**object) {
        let properties = names.iter().map(|name| (*name, Value::Null));
        return Ok(PhpArray::from_iter(properties).into());
    }
    if !object.instance_of("Traversable") {
        return Ok(value.clone());
    }
    let mut items = PhpArray::new();
    for (key, item) in iteration::pairs(call.env, value)? {
        items.insert(Key::from_value(&key).unwrap_or(Key::Int(0)), item);
    }
    Ok(items.into())
}

/// `shuffle()`.
pub fn shuffle(call: &Call<'_>, arguments: Vec<Value>) -> R {
    match array(call, Arguments(arguments).value(0))? {
        Value::Array(items) => core::shuffle(call, vec![items.into()]),
        value => Ok(value),
    }
}

/// `length()`.
pub fn length(call: &Call<'_>, arguments: Vec<Value>) -> R {
    let items = array(call, Arguments(arguments).value(0))?;
    core::length(call, vec![items])
}

/// The number of the page that the request asks for, in its path or in its
/// query, with all parameters of the request.
fn request_parameters() -> Outcome<PhpArray> {
    let request = site::current()?.services()?.request();
    Ok(request.with(|request| {
        let route = arr::isset(request.attributes().all(), "_route_params");
        PhpArray::merge(&[&route.map_or_default(arr::cast), request.query().all()])
    }))
}

/// `paginate()`: an array in pages.
pub fn paginate(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let given = arguments.value(0);
    if given
        .as_object()
        .is_some_and(|object| object.downcast_ref::<Pager>().is_some())
    {
        return Ok(given.clone());
    }
    let page = request_parameters()?
        .get_bytes(b"page")
        .map_or(1, ops::to_int);
    let pager = Pager::of_array(&arguments.array(0), page, arguments.int(1))?;
    Ok(Value::new_object(pager))
}

/// `pager()`: the links to the pages.
pub fn pager(call: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let mut records = arguments.value(0).clone();
    if !records.is_truthy()
        && let Some(global) = call.env.globals().get_bytes(b"records")
    {
        records = global.clone();
    }
    let request = site::current()?.services()?.request();
    let route = request.with(|request| request.attributes().get("_route", Value::Null));
    let mut context = Context::new();
    context.insert("records", records);
    context.insert("surround", arguments.value(5).clone());
    context.insert("class", arguments.value(2).clone());
    context.insert("previous_link_class", arguments.value(3).clone());
    context.insert("next_link_class", arguments.value(4).clone());
    context.insert("route", route);
    context.insert("routeParams", request_parameters()?.into());
    Ok(render(call.env, &arguments.text(1)?, context)?.into())
}

/// `getSortOrder()`: the name of a field, and whether the order is ascending.
/// The order is descending for `-name` and `name DESC`.
fn sort_order(order: &str) -> (&str, bool) {
    let mut parts = order.split(' ');
    let name = parts.next().unwrap_or_default();
    match name.strip_prefix('-') {
        Some(name) => (name, false),
        None => (
            name,
            parts.next().unwrap_or("ASC").eq_ignore_ascii_case("asc"),
        ),
    }
}

/// What `orderHelper()` compares for a record.
struct SortKey {
    text: String,
    time: Option<i64>,
    is_number: bool,
}

impl SortKey {
    fn new(content: &Content, name: &str, locale: &str) -> Outcome<Self> {
        let text = formatted(content, &format!("{{{name}}}"), Some(locale))?.to_lowercase();
        let definition = content.field_definition(name)?.unwrap_or_default();
        Ok(Self {
            time: strtotime(text.as_bytes(), clock::time())
                .ok()
                .flatten()
                .filter(|time| *time != 0),
            is_number: arr::text_of(&definition, "type") == "number",
            text,
        })
    }

    fn compare(&self, other: &Self) -> Ordering {
        let text = |key: &Self| Value::from(key.text.as_str());
        if self.is_number {
            return ops::to_int(&text(self)).cmp(&ops::to_int(&text(other)));
        }
        match (self.time, other.time) {
            (Some(own), Some(other)) => own.cmp(&other),
            _ => ops::compare(&text(self), &text(other)),
        }
    }
}

/// `order()`: records in the order of a field. The second field has no
/// effect in PHP, because the result of the first one is always taken.
pub fn order(call: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let items = array(call, arguments.value(0))?;
    let on = arguments.text(1)?;
    let (name, is_ascending) = sort_order(&on);
    let mut locale = arguments.text(3)?;
    if locale.is_empty() {
        locale = html_lang()?;
    }
    let mut entries = Vec::new();
    for (key, item) in &arr::cast(&items) {
        let content = Content::of_value(item).ok_or_else(|| {
            Thrown::new(
                "TypeError",
                "The filter \"order\" takes only records (Content).",
                0,
            )
        })?;
        let sort_key = SortKey::new(&content, name, &locale)?;
        entries.push((key.clone(), item.clone(), sort_key));
    }
    entries.sort_by(|(_, _, first), (_, _, second)| {
        if is_ascending {
            first.compare(second)
        } else {
            second.compare(first)
        }
    });
    let mut sorted = PhpArray::new();
    for (key, item, _) in entries {
        sorted.insert(key, item);
    }
    Ok(sorted.into())
}
