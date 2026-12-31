//! The documents that describe the API. They are the same for all sites, so
//! `data/api` has them as API Platform makes them (see
//! `scripts/record/api_documents.php`).

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::{Object, PhpArray, Thrown, Value, json};
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_yaml::Flags;

use crate::api::PREFIX;
use crate::api::answer::documentation;
use crate::entity::Outcome;
use crate::support::arr;

const RESOURCES: &str = include_str!("../../data/api/resources.json");
const DOCUMENTATION: &str = include_str!("../../data/api/documentation.json");
const OPEN_API: &str = include_str!("../../data/api/openapi.json");
/// The words of the documents in JSON-LD, by the names of the resources.
const CONTEXTS: [(&str, &str); 7] = [
    (
        "Content",
        include_str!("../../data/api/context_content.json"),
    ),
    ("Field", include_str!("../../data/api/context_field.json")),
    (
        "Relation",
        include_str!("../../data/api/context_relation.json"),
    ),
    ("Error", include_str!("../../data/api/context_error.json")),
    (
        "ConstraintViolation",
        include_str!("../../data/api/context_constraintviolation.json"),
    ),
    (
        "ConstraintViolationList",
        include_str!("../../data/api/context_constraintviolationlist.json"),
    ),
    (
        "Entrypoint",
        include_str!("../../data/api/context_entrypoint.json"),
    ),
];

/// A document as an array. Only an empty object stays an object.
fn read(document: &str) -> Outcome<PhpArray> {
    let value = json::decode_object(document.as_bytes(), 512, false)
        .map_err(|error| Thrown::new("JsonException", error.to_string(), 0))?;
    Ok(arr::cast(&without_objects(&value)))
}

fn without_objects(value: &Value) -> Value {
    let members = match value {
        Value::Array(members) => members.clone(),
        Value::Object(object) => {
            let members = properties(object);
            if members.is_empty() {
                return value.clone();
            }
            members
        }
        _ => return value.clone(),
    };
    let members = members
        .iter()
        .map(|(name, value)| (name.clone(), without_objects(value)));
    members.collect::<PhpArray>().into()
}

fn properties(object: &Object) -> PhpArray {
    object.properties()
}

/// Puts the address of the documentation of this site in the words of a
/// document.
fn with_vocabulary(document: &mut PhpArray, request: &RequestHandle) {
    let vocabulary = format!("{}#", documentation(request));
    let mut context = document.get_bytes(b"@context").map_or_default(arr::cast);
    if context.get_bytes(b"@vocab").is_some() {
        context.insert("@vocab", vocabulary.into());
    } else {
        let mut parts = Vec::new();
        for part in context.values() {
            let mut part = arr::cast(part);
            if part.get_bytes(b"@vocab").is_some() {
                part.insert("@vocab", vocabulary.as_str().into());
            }
            parts.push(part.into());
        }
        context = PhpArray::list(parts);
    }
    document.insert("@context", context.into());
}

/// The names of the resources.
pub fn resources() -> Outcome<PhpArray> {
    read(RESOURCES)
}

/// The documentation in the words of Hydra.
pub fn hydra(request: &RequestHandle) -> Outcome<PhpArray> {
    let mut document = read(DOCUMENTATION)?;
    with_vocabulary(&mut document, request);
    Ok(document)
}

/// The words of a resource, `None` for a name that is not one.
pub fn context(request: &RequestHandle, name: &str) -> Outcome<Option<PhpArray>> {
    let Some((_, document)) = CONTEXTS.iter().find(|(known, _)| *known == name) else {
        return Ok(None);
    };
    let mut document = read(document)?;
    with_vocabulary(&mut document, request);
    Ok(Some(document))
}

/// The documentation for `OpenAPI`.
pub fn open_api() -> Outcome<PhpArray> {
    read(OPEN_API)
}

/// The same as YAML.
pub fn open_api_yaml() -> Outcome<Vec<u8>> {
    symfony_yaml::dump(&open_api()?.into(), 0, 4, Flags::NONE)
        .map(|yaml| yaml.as_bytes().to_vec())
        .map_err(|error| Thrown::new("LogicException", error.to_string(), 0))
}

/// What the script of the page with the documentation reads.
pub fn swagger() -> Outcome<PhpArray> {
    Ok(php_array![
        "url" => format!("{PREFIX}/docs?format=json"),
        "spec" => open_api()?,
        "persistAuthorization" => false,
        "oauth" => php_array![
            "enabled" => false,
            "type" => "oauth2",
            "flow" => "application",
            "tokenUrl" => "",
            "authorizationUrl" => "",
            "scopes" => PhpArray::new(),
            "clientId" => "",
            "clientSecret" => "",
            "pkce" => false,
        ],
        "extraConfiguration" => PhpArray::new(),
        "scalarExtraConfiguration" => PhpArray::new(),
    ])
}
