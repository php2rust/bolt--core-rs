//! The GraphQL API, on the crate `apollo-compiler`: `EntrypointAction` of API
//! Platform with the resolvers for the entities of Bolt.

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

use apollo_compiler::resolvers::{Execution, FieldError, ObjectValue, ResolveInfo, ResolvedValue};
use apollo_compiler::response::{ExecutionResponse, GraphQLError, JsonMap, JsonValue};
use apollo_compiler::validation::Valid;
use apollo_compiler::{ExecutableDocument, Schema};
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use php2rs_compatibility_tools::value::json::{
    self, JSON_HEX_AMP, JSON_HEX_APOS, JSON_HEX_QUOT, JSON_HEX_TAG,
};
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value, ops};
use symfony_http_foundation::request::{ContentValue, Request};
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_kernel::exception::Throwable;

use crate::api::filters::Refused as Unfiltered;
use crate::api::writer::{self, Refused};
use crate::api::{Resource, output, reader};
use crate::controller::backend::{deny_access_unless_granted, services};
use crate::controller::{Page, throwable};
use crate::doctrine::Manager;
use crate::entity::{Entity, Outcome, Relation};
use crate::serialiser;
use crate::support::arr;

/// The flags of `JsonResponse`.
const FLAGS: i64 = JSON_HEX_TAG | JSON_HEX_APOS | JSON_HEX_AMP | JSON_HEX_QUOT;
const DEPTH: usize = 512;

/// The schema that API Platform makes for the entities of Bolt (see
/// `scripts/record/graphql_schema.php`).
static SCHEMA: LazyLock<Result<Valid<Schema>, String>> = LazyLock::new(|| {
    let schema = include_str!("../../data/api/schema.graphql");
    Schema::parse_and_validate(schema, "schema.graphql").map_err(|error| error.to_string())
});

/// What a client asks for.
#[derive(Default)]
struct Asked {
    query: Option<String>,
    operation: Option<String>,
    variables: PhpArray,
}

/// `decodeVariables()`.
fn decode_variables(text: &str) -> Result<PhpArray, &'static str> {
    match json::decode_assoc(text.as_bytes(), DEPTH, false) {
        Ok(Value::Array(variables)) => Ok(variables),
        _ => Err("GraphQL variables are not valid JSON."),
    }
}

impl Asked {
    /// Takes the parts that an array has.
    fn read(&mut self, data: &PhpArray) -> Result<(), &'static str> {
        if let Some(query) = arr::isset(data, "query") {
            self.query = Some(arr::text(query));
        }
        if let Some(operation) = arr::isset(data, "operationName") {
            self.operation = Some(arr::text(operation));
        }
        match arr::isset(data, "variables") {
            None => {}
            Some(Value::Array(variables)) => self.variables = variables.clone(),
            Some(text) => self.variables = decode_variables(&arr::text(text))?,
        }
        Ok(())
    }

    /// `parseRequest()`. Files do not come with a request, because no type of
    /// Bolt has one.
    fn of_request(request: &RequestHandle) -> Result<Self, &'static str> {
        let mut asked = Self::default();
        let mut parameters = request.with(|request| request.query().all().clone());
        if arr::is_empty(&parameters, "variables") {
            parameters.remove(&"variables".into());
        }
        asked.read(&parameters)?;
        let method = request.with_mut(Request::get_method);
        if method.map_or(true, |method| method.as_bytes() != b"POST") {
            return Ok(asked);
        }
        let format = request.with(Request::get_content_type_format);
        match format.as_ref().map(|format| format.as_bytes()) {
            Some(b"json") => {
                let content = match request.with_mut(|request| request.get_content(false)) {
                    Ok(ContentValue::String(content)) => content,
                    _ => return Err("GraphQL data is not valid JSON."),
                };
                match json::decode_assoc(content.as_bytes(), DEPTH, false) {
                    Ok(Value::Array(data)) => asked.read(&data)?,
                    _ => return Err("GraphQL data is not valid JSON."),
                }
            }
            Some(b"form") => {
                return Err("GraphQL multipart request does not respect the specification.");
            }
            _ => {}
        }
        Ok(asked)
    }
}

/// A value of PHP as the executor has it.
fn to_json(value: &Value) -> Result<JsonValue, FieldError> {
    let encoded = json::encode(value, 0, DEPTH)
        .ok()
        .and_then(|encoded| encoded.json);
    encoded
        .and_then(|text| serde_json::from_slice(text.as_bytes()).ok())
        .ok_or_else(internal)
}

/// An argument as a value of PHP.
fn from_json(value: &JsonValue) -> Value {
    let text = serde_json::to_vec(value).unwrap_or_default();
    json::decode_assoc(&text, DEPTH, false).unwrap_or_default()
}

fn internal() -> FieldError {
    FieldError {
        message: "Internal server error".to_owned(),
    }
}

fn denied(_: Throwable) -> FieldError {
    FieldError {
        message: "Access Denied.".to_owned(),
    }
}

/// The error for a client. An error that is not the fault of the client has
/// no details.
fn failed(_: Thrown) -> FieldError {
    internal()
}

fn cursor(number: i64) -> String {
    BASE64_STANDARD.encode(number.to_string())
}

/// The number in a cursor.
fn position(name: &str, arguments: &PhpArray) -> Result<Option<i64>, FieldError> {
    let Some(text) = arr::isset(arguments, name).map(arr::text) else {
        return Ok(None);
    };
    if text.is_empty() {
        return Err(FieldError {
            message: "Empty cursor is invalid".to_owned(),
        });
    }
    let decoded = BASE64_STANDARD.decode(&text);
    let decoded = decoded
        .ok()
        .and_then(|number| String::from_utf8(number).ok());
    let number = decoded.and_then(|number| number.parse().ok());
    number.map(Some).ok_or_else(|| FieldError {
        message: format!("Cursor {text} is invalid"),
    })
}

/// `Pagination`: which part of a list the arguments ask for.
struct Range {
    before: Option<i64>,
    after: Option<i64>,
    last: Option<i64>,
    limit: i64,
}

impl Range {
    fn new(arguments: &PhpArray) -> Result<Self, FieldError> {
        let count = |name: &str| arr::isset(arguments, name).map(ops::to_int);
        let last = count("last");
        let limit = last.or_else(|| count("first")).unwrap_or(reader::PER_PAGE);
        let before = position("before", arguments)?;
        let after = position("after", arguments)?;
        let is_negative = |number: Option<i64>| number.is_some_and(|number| number < 0);
        if limit < 0 || is_negative(before) || after.is_some_and(|after| after < -1) {
            return Err(FieldError {
                message: "The limits of a list must not be negative.".to_owned(),
            });
        }
        Ok(Self {
            before,
            after,
            last,
            limit: before.map_or(limit, |before| limit.min(before)),
        })
    }

    /// The first thing and the number of things.
    fn of(&self, total: i64) -> (i64, i64) {
        let first = match (self.after, self.before, self.last) {
            (Some(after), ..) => after.saturating_add(1),
            (None, Some(before), _) => before - self.limit,
            (None, None, Some(last)) => (total - last).max(0),
            (None, None, None) => 0,
        };
        (first, self.limit)
    }
}

/// Finds things and changes them.
struct Root<'a> {
    manager: &'a Manager,
    type_name: &'a str,
    /// The numbers of the errors that have one, by their texts.
    statuses: &'a RefCell<HashMap<String, i64>>,
}

impl Root<'_> {
    fn allow(&self, permission: &str) -> Result<(), FieldError> {
        deny_access_unless_granted(permission, &Value::Null).map_err(|error| {
            let error = denied(error);
            self.statuses
                .borrow_mut()
                .insert(error.message.clone(), 403);
            error
        })
    }

    /// The thing with an address.
    fn find(&self, address: &str, expected: Option<Resource>) -> Result<Option<Thing>, FieldError> {
        let is_expected =
            |resource: &Resource| expected.is_none_or(|expected| expected == *resource);
        let found = Resource::ALL.into_iter().filter(is_expected);
        let found = found
            .filter_map(|resource| resource.id_of_address(address).map(|id| (resource, id)))
            .next();
        let Some((resource, id)) = found else {
            let expected = expected.map_or("Node", Resource::name);
            return Err(FieldError {
                message: format!("Item \"{address}\" did not match expected type \"{expected}\"."),
            });
        };
        let entity = reader::item(self.manager, resource, ops::to_int(&id.into()));
        entity
            .and_then(|entity| {
                entity
                    .map(|entity| Thing::new(resource, entity))
                    .transpose()
            })
            .map_err(failed)
    }

    fn list(&self, resource: Resource, arguments: &PhpArray) -> Result<List, FieldError> {
        let range = Range::new(arguments)?;
        let named = arguments.iter().map(|(name, value)| {
            let name = arr::key_text(name);
            (
                name.strip_suffix("_list").unwrap_or(&name).to_owned(),
                value.clone(),
            )
        });
        let filters: PhpArray = named.collect();
        let found = reader::window(self.manager, resource, &filters, |total| range.of(total));
        let (items, total) = found.map_err(|error| match error {
            Unfiltered::Address => internal(),
            Unfiltered::Failed(error) => failed(error),
        })?;
        let items = items
            .values()
            .map(|entity| Thing::new(resource, entity.clone()));
        Ok(List {
            resource,
            items: items.collect::<Outcome<_>>().map_err(failed)?,
            total,
            first: range.of(total).0,
            limit: range.limit,
        })
    }

    /// `update_contentContent` and the like.
    fn change(&self, name: &str, arguments: &PhpArray) -> Result<Changed, FieldError> {
        let is_deletion = name.starts_with("delete_");
        let resource = Resource::ALL
            .into_iter()
            .find(|resource| name.ends_with(resource.name()));
        let resource = resource.ok_or_else(internal)?;
        let mut input = arr::part(arguments, "input");
        let address = arr::text_of(&input, "id");
        let Some(thing) = self.find(&address, Some(resource))? else {
            let message = format!("Item \"{address}\" not found.");
            self.statuses.borrow_mut().insert(message.clone(), 404);
            return Err(FieldError { message });
        };
        self.allow(if is_deletion {
            "api:delete"
        } else {
            "api:post"
        })?;
        if is_deletion {
            writer::remove(self.manager, &thing.entity).map_err(failed)?;
        } else {
            input.remove(&"id".into());
            // The document of a record names only its address.
            if let Some(Value::Array(content)) = arr::isset(&input, "content").cloned() {
                match arr::isset(&content, "id") {
                    Some(address) => input.insert("content", address.clone()),
                    None => drop(input.remove(&"content".into())),
                }
            }
            writer::apply(self.manager, &thing.entity, &input).map_err(|error| match error {
                Refused::Document(message) => {
                    self.statuses.borrow_mut().insert(message.clone(), 400);
                    FieldError { message }
                }
                Refused::Failed(error) => failed(error),
            })?;
        }
        Ok(Changed {
            type_name: format!("{name}Payload"),
            thing,
            client_id: arr::isset(&input, "clientMutationId")
                .cloned()
                .unwrap_or_default(),
        })
    }
}

impl ObjectValue for Root<'_> {
    fn type_name(&self) -> &str {
        self.type_name
    }

    fn resolve_field<'a>(
        &'a self,
        info: &'a ResolveInfo<'a>,
    ) -> Result<ResolvedValue<'a>, FieldError> {
        let arguments = arr::cast(&from_json(&JsonValue::Object(info.arguments().clone())));
        let name = info.field_name();
        if self.type_name == "Mutation" {
            return self.change(name, &arguments).map(ResolvedValue::object);
        }
        self.allow("api:get")?;
        if let Some(resource) = Resource::ALL
            .into_iter()
            .find(|resource| resource.path() == name)
        {
            return self.list(resource, &arguments).map(ResolvedValue::object);
        }
        let expected = Resource::ALL
            .into_iter()
            .find(|resource| resource.name().eq_ignore_ascii_case(name));
        let thing = self.find(&arr::text_of(&arguments, "id"), expected)?;
        Ok(ResolvedValue::nullable_object(thing))
    }
}

/// A record, a field or a relation.
struct Thing {
    resource: Resource,
    entity: Value,
    /// A thing that is deleted keeps its address.
    address: String,
    /// The members of a field.
    members: OnceCell<PhpArray>,
}

impl Thing {
    fn new(resource: Resource, entity: Value) -> Outcome<Self> {
        Ok(Self {
            resource,
            address: output::address(resource, &entity)?,
            entity,
            members: OnceCell::new(),
        })
    }

    fn member(&self, name: &str) -> Outcome<Value> {
        // A record can have many fields to read, so read only what the client
        // asks for.
        if self.resource == Resource::Contents {
            return serialiser::member(&self.entity, self.resource.group(), name);
        }
        let members = match self.members.get() {
            Some(members) => members,
            None => {
                let members = output::members(self.resource, &self.entity)?;
                self.members.get_or_init(|| members)
            }
        };
        Ok(arr::isset(members, name).cloned().unwrap_or_default())
    }
}

impl ObjectValue for Thing {
    fn type_name(&self) -> &str {
        self.resource.name()
    }

    fn resolve_field<'a>(
        &'a self,
        info: &'a ResolveInfo<'a>,
    ) -> Result<ResolvedValue<'a>, FieldError> {
        let member = match info.field_name() {
            "id" => return Ok(ResolvedValue::leaf(self.address.as_str())),
            "_id" => self
                .resource
                .id_of_address(&self.address)
                .map_or(Value::Null, |id| ops::to_int(&id.into()).into()),
            name @ ("fromContent" | "toContent") => {
                let content = Relation::of_value(&self.entity).map(|relation| {
                    if name == "toContent" {
                        relation.target()
                    } else {
                        relation.source()
                    }
                });
                let content = content.transpose().map_err(failed)?.flatten();
                let content = content.map(|content| Self::new(Resource::Contents, content.value()));
                let content = content.transpose().map_err(failed)?;
                return Ok(ResolvedValue::nullable_object(content));
            }
            name => self.member(name).map_err(failed)?,
        };
        to_json(&member).map(ResolvedValue::Leaf)
    }
}

/// A part of a list with cursors.
struct List {
    resource: Resource,
    items: Vec<Thing>,
    total: i64,
    /// The number of the first thing in the whole list.
    first: i64,
    limit: i64,
}

impl ObjectValue for List {
    fn type_name(&self) -> &str {
        match self.resource {
            Resource::Contents => "ContentCursorConnection",
            Resource::Fields => "FieldCursorConnection",
            Resource::Relations => "RelationCursorConnection",
        }
    }

    fn resolve_field<'a>(
        &'a self,
        info: &'a ResolveInfo<'a>,
    ) -> Result<ResolvedValue<'a>, FieldError> {
        match info.field_name() {
            "totalCount" => Ok(ResolvedValue::leaf(self.total)),
            "pageInfo" => Ok(ResolvedValue::object(PageInfo(self))),
            "edges" => {
                let edges = (self.first..).zip(&self.items);
                Ok(ResolvedValue::list(edges.map(|(number, thing)| {
                    ResolvedValue::object(Edge { number, thing })
                })))
            }
            _ => Err(self.unknown_field_error(info)),
        }
    }
}

struct PageInfo<'a>(&'a List);

impl ObjectValue for PageInfo<'_> {
    fn type_name(&self) -> &str {
        match self.0.resource {
            Resource::Contents => "ContentPageInfo",
            Resource::Fields => "FieldPageInfo",
            Resource::Relations => "RelationPageInfo",
        }
    }

    fn resolve_field<'a>(
        &'a self,
        info: &'a ResolveInfo<'a>,
    ) -> Result<ResolvedValue<'a>, FieldError> {
        let Self(list) = self;
        let count = i64::try_from(list.items.len()).unwrap_or(i64::MAX);
        let has_things = list.total > 0;
        let cursor = |number: i64| {
            has_things
                .then(|| cursor(number))
                .map_or(JsonValue::Null, JsonValue::from)
        };
        Ok(ResolvedValue::Leaf(match info.field_name() {
            "startCursor" => cursor(list.first),
            "endCursor" => cursor((list.first + count - 1).max(0)),
            "hasPreviousPage" => (has_things && list.first > 0).into(),
            "hasNextPage" => (list.first.saturating_add(list.limit) < list.total).into(),
            _ => return Err(self.unknown_field_error(info)),
        }))
    }
}

struct Edge<'a> {
    number: i64,
    thing: &'a Thing,
}

impl ObjectValue for Edge<'_> {
    fn type_name(&self) -> &str {
        match self.thing.resource {
            Resource::Contents => "ContentEdge",
            Resource::Fields => "FieldEdge",
            Resource::Relations => "RelationEdge",
        }
    }

    fn resolve_field<'a>(
        &'a self,
        info: &'a ResolveInfo<'a>,
    ) -> Result<ResolvedValue<'a>, FieldError> {
        match info.field_name() {
            "cursor" => Ok(ResolvedValue::leaf(cursor(self.number))),
            "node" => Ok(ResolvedValue::object(Borrowed(self.thing))),
            _ => Err(self.unknown_field_error(info)),
        }
    }
}

/// A thing that a list has.
struct Borrowed<'a>(&'a Thing);

impl ObjectValue for Borrowed<'_> {
    fn type_name(&self) -> &str {
        self.0.type_name()
    }

    fn resolve_field<'a>(
        &'a self,
        info: &'a ResolveInfo<'a>,
    ) -> Result<ResolvedValue<'a>, FieldError> {
        self.0.resolve_field(info)
    }
}

/// The answer for a change.
struct Changed {
    type_name: String,
    thing: Thing,
    client_id: Value,
}

impl ObjectValue for Changed {
    fn type_name(&self) -> &str {
        &self.type_name
    }

    fn resolve_field<'a>(
        &'a self,
        info: &'a ResolveInfo<'a>,
    ) -> Result<ResolvedValue<'a>, FieldError> {
        if info.field_name() == "clientMutationId" {
            return to_json(&self.client_id).map(ResolvedValue::Leaf);
        }
        Ok(ResolvedValue::object(Borrowed(&self.thing)))
    }
}

/// The answer when there is no result.
fn errors(errors: Vec<GraphQLError>) -> ExecutionResponse {
    ExecutionResponse { errors, data: None }
}

fn execute(asked: &Asked, query: &str) -> Result<ExecutionResponse, Throwable> {
    let schema = SCHEMA
        .as_ref()
        .map_err(|error| throwable(Thrown::new("LogicException", error.as_str(), 0)))?;
    let document = match ExecutableDocument::parse_and_validate(schema, query, "query.graphql") {
        Ok(document) => document,
        Err(error) => {
            return Ok(errors(
                error.errors.iter().map(|error| error.to_json()).collect(),
            ));
        }
    };
    let operation = match document.operations.get(asked.operation.as_deref()) {
        Ok(operation) => operation,
        Err(error) => return Ok(errors(vec![error.to_graphql_error(&document.sources)])),
    };
    let variables: JsonMap = asked
        .variables
        .iter()
        .filter_map(|(name, value)| Some((arr::key_text(name).into(), to_json(value).ok()?)))
        .collect();
    let services = services()?;
    let statuses = RefCell::default();
    let root = Root {
        manager: services.manager(),
        type_name: operation.object_type().as_str(),
        statuses: &statuses,
    };
    let execution = Execution::new(schema, &document)
        .operation(operation)
        .raw_variable_values(&variables);
    let mut response = match execution.execute_sync(&root) {
        Ok(response) => response,
        Err(error) => errors(vec![error.to_graphql_error(&document.sources)]),
    };
    for error in &mut response.errors {
        if let Some(message) = error.message.strip_prefix("resolver error: ") {
            error.message = message.to_owned();
        }
        if let Some(status) = statuses.borrow().get(&error.message) {
            error.extensions.insert("status", (*status).into());
        }
    }
    Ok(response)
}

/// The answer for a request. Errors have the number 200 too.
pub fn answer(request: &RequestHandle) -> Page {
    let refused = |message: &str| {
        let mut error = GraphQLError::new(
            message,
            None,
            &apollo_compiler::parser::SourceMap::default(),
        );
        error.extensions.insert("status", 400.into());
        errors(vec![error])
    };
    let response = match Asked::of_request(request) {
        Err(message) => refused(message),
        Ok(asked) => match &asked.query {
            None => refused("GraphQL query is not valid."),
            Some(query) => execute(&asked, query)?,
        },
    };
    let failure = |message: String| throwable(Thrown::new("JsonException", message, 0));
    // An answer without a result has no `data`.
    let text = match &response.data {
        Some(_) => serde_json::to_vec(&response),
        None => serde_json::to_vec(&BTreeMap::from([("errors", &response.errors)])),
    };
    let text = text.map_err(|error| failure(error.to_string()))?;
    let value =
        json::decode_object(&text, DEPTH, false).map_err(|error| failure(error.to_string()))?;
    let text = json::encode(&value, FLAGS, DEPTH)
        .ok()
        .and_then(|encoded| encoded.json);
    super::answer::plain_json(text.map(Into::into).unwrap_or_default())
}
