//! Changes and deletes the things of the API, as the processors of API Platform
//! and `Bolt\Api\ContentProcessor` do.
//!
//! In Bolt a `PUT` makes a new entity from the document and loses each member
//! that the document does not have. Here a `PUT` changes only the members that
//! the document has.

use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value, json, ops};
use php2rs_doctrine_orm::run_now::run_now;
use symfony_http_foundation::request::ContentValue;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_kernel::exception::{HttpArgs, HttpException, Throwable};
use symfony_serializer::normalizer::{DateTimeNormalizer, DenormalizerInterface};

use crate::api::format::{Format, JSON_API, JSON_LD};
use crate::api::{Resource, reader};
use crate::controller::throwable;
use crate::doctrine::Manager;
use crate::entity::{Content, Entity, Field, Outcome, Relation};
use crate::site;
use crate::support::arr;

/// Why a thing was not changed.
#[derive(Debug)]
pub(super) enum Refused {
    /// The document is wrong. The text says how.
    Document(String),
    Failed(Thrown),
}

impl From<Thrown> for Refused {
    fn from(error: Thrown) -> Self {
        Self::Failed(error)
    }
}

impl Refused {
    fn throwable(self) -> Throwable {
        match self {
            Self::Document(message) => {
                HttpException::bad_request(HttpArgs::message(message)).throwable()
            }
            Self::Failed(error) => throwable(error),
        }
    }
}

pub(super) type Change<T = ()> = Result<T, Refused>;

fn refused<T>(message: impl Into<String>) -> Change<T> {
    Err(Refused::Document(message.into()))
}

/// The error for a value of another type than the document must have there.
/// `expected` has its own quotes.
fn wrong_type<T>(name: &str, expected: &str, value: &Value) -> Change<T> {
    let kind = value.gettype();
    refused(format!(
        "The type of the \"{name}\" attribute must be {expected}, \"{kind}\" given."
    ))
}

fn not_a_document<T>(resource: Resource, value: &Value) -> Change<T> {
    let or_address = if matches!(value, Value::String(_)) {
        ""
    } else {
        " or \"string\" (IRI)"
    };
    refused(format!(
        "The type of the \"{}\" resource must be \"array\" (nested document){or_address}, \
         \"{}\" given.",
        resource.class(),
        value.gettype()
    ))
}

/// The members of the thing in the text of a request.
fn members(request: &RequestHandle, format: Format, resource: Resource) -> Change<PhpArray> {
    let content = match request.with_mut(|request| request.get_content(false)) {
        Ok(ContentValue::String(text)) => text.as_bytes().to_vec(),
        _ => Vec::new(),
    };
    let document = json::decode_assoc(&content, 512, false);
    let Ok(document) = document else {
        return refused("Syntax error");
    };
    let Value::Array(document) = document else {
        return not_a_document(resource, &document);
    };
    if format != JSON_API {
        return Ok(document);
    }
    let data = arr::part(&document, "data");
    let mut members = arr::part(&data, "attributes");
    for (name, relation) in &arr::part(&data, "relationships") {
        let data = arr::part(&arr::cast(relation), "data");
        let address = arr::isset(&data, "id").cloned().unwrap_or_default();
        members.insert(name.clone(), address);
    }
    if let Some(id) = arr::isset(&data, "id") {
        members.insert("id", id.clone());
    }
    Ok(members)
}

/// Refuses a document that says it is another thing than the address.
fn check_address(format: Format, resource: Resource, id: i64, members: &PhpArray) -> Change {
    if format == JSON_LD
        && resource == Resource::Contents
        && let Some(stated) = arr::isset(members, "id")
        && !matches!(stated, Value::Int(_))
    {
        return wrong_type("id", "\"int\"", stated);
    }
    let name = if format == JSON_LD { "@id" } else { "id" };
    let stated = arr::isset(members, name);
    let Some(stated) = stated.map(arr::text) else {
        return Ok(());
    };
    let address = if stated.starts_with('/') {
        stated
    } else {
        resource.address(&stated)
    };
    if resource.id_of_address(&address) == Some(&*id.to_string()) {
        return Ok(());
    }
    refused(format!(
        "The iri \"{address}\" does not reference the correct resource."
    ))
}

/// A member that must be a text.
fn text(members: &PhpArray, name: &str) -> Change<Option<String>> {
    match members.get_bytes(name.as_bytes()) {
        None => Ok(None),
        Some(value @ Value::String(_)) => Ok(Some(arr::text(value))),
        Some(other) => wrong_type(name, "\"string\"", other),
    }
}

/// A member that is the address of a record.
fn record(manager: &Manager, members: &PhpArray, name: &str) -> Change<Option<Content>> {
    let address = match members.get_bytes(name.as_bytes()) {
        None => return Ok(None),
        Some(value @ Value::String(_)) => arr::text(value),
        Some(other) if name == "content" => return not_a_document(Resource::Contents, other),
        Some(other) => {
            return wrong_type(
                name,
                r#""array" (nested document) or "string" (IRI)"#,
                other,
            );
        }
    };
    let Some(id) = Resource::Contents.id_of_address(&address) else {
        return refused(format!("Invalid IRI \"{address}\"."));
    };
    let found = reader::item(manager, Resource::Contents, ops::to_int(&id.into()))?;
    match found.as_ref().and_then(Content::of_value) {
        Some(record) => Ok(Some(record)),
        None => refused(format!("Item not found for \"{address}\".")),
    }
}

/// A member that is a date, `null` when the document takes the date away.
fn date(members: &PhpArray, name: &str) -> Change<Option<Value>> {
    let value = match members.get_bytes(name.as_bytes()) {
        None => return Ok(None),
        Some(Value::Null) if name != "createdAt" => return Ok(Some(Value::Null)),
        Some(value) => value.clone(),
    };
    DateTimeNormalizer::default()
        .denormalize(value, "DateTime", None, &PhpArray::new())
        .map(Some)
        .or_else(|error| refused(error.to_thrown().message.to_string_lossy()))
}

fn change_content(record: &Content, members: &PhpArray) -> Change {
    if let Some(slug) = text(members, "contentType")? {
        let types = site::current()?.config().get("contenttypes");
        let types = types.as_ref().map_or_default(arr::cast);
        if arr::isset(&types, &slug).is_none() {
            return refused(format!("There is no content type \"{slug}\"."));
        }
        record.write("contentType", slug)?;
        record.set_definition_from(&types)?;
    }
    if let Some(status) = text(members, "status")? {
        record.set_status(&status)?;
    }
    for name in ["createdAt", "modifiedAt", "publishedAt", "depublishedAt"] {
        if let Some(date) = date(members, name)? {
            record.set_date(name, &date)?;
        }
    }
    match members.get_bytes(b"fields") {
        None => Ok(()),
        Some(Value::Array(fields)) => fields
            .values()
            .try_for_each(|field| change_field_of(record, field)),
        Some(other) => wrong_type("fields", "\"array\"", other),
    }
}

/// Changes one field with a document in the document of its record. The address
/// of a field changes nothing.
fn change_field_of(record: &Content, field: &Value) -> Change {
    let members = match field {
        Value::Array(members) => members,
        Value::String(_) => return Ok(()),
        other => return not_a_document(Resource::Fields, other),
    };
    let Some(name) = text(members, "name")? else {
        return refused("A field of a record must have a \"name\".");
    };
    if !record.has_field_defined(&name)? {
        return refused(format!("The content type has no field \"{name}\"."));
    }
    let Some(value) = members.get_bytes(b"value") else {
        return Ok(());
    };
    record.set_field_value(&name, value.clone(), None)?;
    Ok(())
}

fn change_field(manager: &Manager, field: &Field, members: &PhpArray) -> Change {
    let owner = field.content()?;
    let content = record(manager, members, "content")?;
    let name = text(members, "name")?.map_or_else(|| field.name(), Ok)?;
    let content = content.or(owner);
    if let Some(content) = &content
        && !field.has_parent()?
        && !content.has_field_defined(&name)?
    {
        return refused(format!("The content type has no field \"{name}\"."));
    }
    field.set_name(&name)?;
    field.write(
        "content",
        content.as_ref().map_or(Value::Null, Entity::value),
    )?;
    if let Some(value) = members.get_bytes(b"value") {
        field.set_value(value.clone())?;
    }
    // The record keeps its title in the database.
    if let Some(content) = content {
        content.set_title()?;
        content.set_list_format()?;
    }
    Ok(())
}

fn change_relation(manager: &Manager, relation: &Relation, members: &PhpArray) -> Change {
    for name in ["fromContent", "toContent"] {
        if let Some(record) = record(manager, members, name)? {
            relation.write(name, record.value())?;
        }
    }
    relation
        .set_definition()
        .map_err(|error| Refused::Document(error.message.to_string_lossy().into_owned()))?;
    match members.get_bytes(b"position") {
        None => Ok(()),
        Some(Value::Int(position)) => Ok(relation.write("position", *position)?),
        Some(other) => wrong_type("position", "\"int\"", other),
    }
}

/// Changes a thing and stores it. After an error the manager forgets all
/// entities, so that no later change of the request stores a part of this one.
pub(super) fn apply(manager: &Manager, entity: &Value, members: &PhpArray) -> Change {
    let write = || -> Change {
        if let Some(content) = Content::of_value(entity) {
            change_content(&content, members)?;
            content.set_title()?;
            content.set_list_format()?;
        } else if let Some(field) = Field::of_value(entity) {
            change_field(manager, &field, members)?;
        } else if let Some(relation) = Relation::of_value(entity) {
            change_relation(manager, &relation, members)?;
        }
        run_now(manager.flush())?;
        Ok(())
    };
    let written = write();
    if written.is_err() {
        manager.clear()?;
    }
    written
}

/// Changes a thing with the document of a request.
pub fn change(
    manager: &Manager,
    request: &RequestHandle,
    format: Option<Format>,
    resource: Resource,
    (id, entity): (i64, &Value),
) -> Result<(), Throwable> {
    let Some(format) = format else {
        let missing = HttpArgs::message("The \"Content-Type\" header must exist.");
        return Err(HttpException::unsupported_media_type(missing).throwable());
    };
    members(request, format, resource)
        .and_then(|members| {
            check_address(format, resource, id, &members)?;
            apply(manager, entity, &members)
        })
        .map_err(Refused::throwable)
}

/// Deletes a thing.
pub fn remove(manager: &Manager, entity: &Value) -> Outcome<()> {
    if let Value::Object(entity) = entity {
        run_now(manager.remove(entity))?;
    }
    run_now(manager.flush())
}
