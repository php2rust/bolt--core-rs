//! The actions of the API (see [`crate::api`]).

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::{PhpArray, Value, ops};
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_foundation::response::{Response, status_text};
use symfony_http_kernel::controller::Parameter;
use symfony_http_kernel::controller_resolver::{ClassRegistry, DeclarationError};
use symfony_http_kernel::exception::Throwable;

use crate::api::answer::{self, Headers, Problem};
use crate::api::format::{
    self, DOCUMENTATION, Format, HTML, JSON_LD, OPEN_API, OPEN_API_YAML, RESOURCES,
};
use crate::api::{PREFIX, Resource, documents, graphql, output, reader, writer};
use crate::controller::backend::{deny_access_unless_granted, services};
use crate::controller::{Page, action, class, not_found, render, throwable};

const CLASS: &str = "Bolt\\Api\\Controller";
/// What a client can do with a list.
const LIST: &str = "OPTIONS, HEAD, GET";
/// What a client can do with one thing.
const ITEM: &str = "OPTIONS, HEAD, GET, PUT, DELETE";

pub(super) fn declare(classes: &mut ClassRegistry) -> Result<(), DeclarationError> {
    let id = || vec![Parameter::new("id")];
    let actions = vec![
        action("collection", Vec::new(), |arguments| {
            collection(&arguments.request()?)
        }),
        action(
            "fieldsOfContent",
            vec![Parameter::new("contentId")],
            |arguments| fields_of_content(&arguments.request()?, &arguments.text(1)),
        ),
        action("item", id(), |arguments| {
            item(&arguments.request()?, &arguments.text(1))
        }),
        action("replace", id(), |arguments| {
            replace(&arguments.request()?, &arguments.text(1))
        }),
        action("remove", id(), |arguments| {
            remove(&arguments.request()?, &arguments.text(1))
        }),
        action("documentation", Vec::new(), |arguments| {
            documentation(&arguments.request()?)
        }),
        action("graphql", Vec::new(), |arguments| {
            graphql::answer(&arguments.request()?)
        }),
        action("context", vec![Parameter::new("shortName")], |arguments| {
            context(&arguments.request()?, &arguments.text(1))
        }),
        action("error", vec![Parameter::new("status")], |arguments| {
            error(&arguments.request()?, &arguments.text(1))
        }),
        action("notExposed", Vec::new(), |_| {
            Err(not_found(
                "This route is not exposed on purpose. It generates an IRI for a collection \
                 resource without identifier nor item operation.",
            ))
        }),
    ];
    classes.declare_class(class(CLASS, None, actions))
}

fn resource(request: &RequestHandle) -> Result<Resource, Throwable> {
    Resource::of_request(request).ok_or_else(|| not_found("Not Found"))
}

fn collection(request: &RequestHandle) -> Page {
    let resource = resource(request)?;
    let format = format::of_request(request, RESOURCES)?;
    deny_access_unless_granted("api:get", &Value::Null)?;
    list(request, resource, format, None)
}

/// The fields of one record. As in PHP, this list has no permission of its own.
fn fields_of_content(request: &RequestHandle, content: &str) -> Page {
    let content = ops::to_int(&content.into());
    let format = format::of_request(request, RESOURCES)?;
    list(request, Resource::Fields, format, Some(content))
}

fn list(request: &RequestHandle, resource: Resource, format: Format, content: Option<i64>) -> Page {
    let services = services()?;
    let parameters = reader::filters(request, format);
    let pager = reader::collection(services.manager(), resource, &parameters, content)?;
    let address = match content {
        Some(content) => format!(
            "{}/fields",
            Resource::Contents.address(&content.to_string())
        ),
        None => format!("{PREFIX}/{}", resource.path()),
    };
    let document = output::collection(request, format, resource, &pager, &address);
    let headers = Headers::of_resource(request, format, &address, LIST);
    answer::document(
        request,
        format,
        &document.map_err(throwable)?.into(),
        headers,
    )
}

fn item(request: &RequestHandle, id: &str) -> Page {
    let resource = resource(request)?;
    let format = format::of_request(request, RESOURCES)?;
    deny_access_unless_granted("api:get", &Value::Null)?;
    let (id, entity) = find(resource, id)?;
    shown(request, resource, format, id, &entity)
}

/// The thing with an id. As in PHP, `3abc` is the number 3.
fn find(resource: Resource, id: &str) -> Result<(i64, Value), Throwable> {
    let id = ops::to_int(&id.into());
    let entity = reader::item(services()?.manager(), resource, id).map_err(throwable)?;
    let entity = entity.ok_or_else(|| not_found("Not Found"))?;
    Ok((id, entity))
}

/// Changes a thing, and shows it.
fn replace(request: &RequestHandle, id: &str) -> Page {
    let resource = resource(request)?;
    let format = format::of_request(request, RESOURCES)?;
    let input = format::of_content(request, RESOURCES)?;
    deny_access_unless_granted("api:post", &Value::Null)?;
    let (id, entity) = find(resource, id)?;
    writer::change(
        services()?.manager(),
        request,
        input,
        resource,
        (id, &entity),
    )?;
    shown(request, resource, format, id, &entity)
}

fn remove(request: &RequestHandle, id: &str) -> Page {
    let resource = resource(request)?;
    format::of_request(request, RESOURCES)?;
    deny_access_unless_granted("api:delete", &Value::Null)?;
    let (_, entity) = find(resource, id)?;
    writer::remove(services()?.manager(), &entity).map_err(throwable)?;
    answer::empty(request, ITEM)
}

/// One thing.
fn shown(
    request: &RequestHandle,
    resource: Resource,
    format: Format,
    id: i64,
    entity: &Value,
) -> Page {
    let document = output::item(request, format, resource, entity).map_err(throwable)?;
    let headers = Headers::of_resource(request, format, &resource.address(&id.to_string()), ITEM);
    answer::document(request, format, &document.into(), headers)
}

/// `DocumentationAction`.
fn documentation(request: &RequestHandle) -> Page {
    let format = format::of_request(request, DOCUMENTATION)?;
    let shown = |document: Result<PhpArray, _>, format| {
        let document = document.map_err(throwable)?;
        answer::document(request, format, &document.into(), Headers::default())
    };
    if format == HTML {
        documentation_page(request)
    } else if format == OPEN_API {
        shown(documents::open_api(), format)
    } else if format == OPEN_API_YAML {
        let yaml = documents::open_api_yaml().map_err(throwable)?;
        answer::text(request, format.types[0], yaml, Headers::default())
    } else {
        // A client that takes all formats gets the names of the resources.
        match format::of_request(request, RESOURCES) {
            Ok(format) if format != JSON_LD => shown(documents::resources(), format),
            _ => shown(documents::hydra(request), format),
        }
    }
}

/// `SwaggerUiProcessor`: the page of the control panel with the documentation.
fn documentation_page(request: &RequestHandle) -> Page {
    let formats = DOCUMENTATION.iter().map(|format| {
        let types = format.types.iter().map(|&media_type| media_type.into());
        (format.name, Value::from(PhpArray::list(types)))
    });
    let response = render(
        &["@ApiPlatform/SwaggerUi/index.html.twig".to_owned()],
        php_array![
            "formats" => formats.collect::<PhpArray>(),
            "swagger_data" => documents::swagger().map_err(throwable)?,
        ],
    )?;
    let link = answer::documentation_link(request);
    let page =
        response.with(|response| response.get_content().map(|page| page.as_bytes().to_vec()));
    let tag = answer::tag(&page.unwrap_or_default())?;
    for (name, value) in [("Link", &*link), ("ETag", &*tag), ("Vary", "Accept")] {
        let set =
            |response: &mut Response| response.headers_mut().set(name.as_bytes(), value, true);
        response.with_mut(set).map_err(super::foundation)?;
    }
    Ok(response)
}

fn context(request: &RequestHandle, name: &str) -> Page {
    format::of_request(request, &[JSON_LD])?;
    let document = documents::context(request, name).map_err(throwable)?;
    let document = document.ok_or_else(|| not_found("Not Found"))?;
    answer::document(request, JSON_LD, &document.into(), Headers::default())
}

/// What an error means, for `/api/errors/404`.
fn error(request: &RequestHandle, status: &str) -> Page {
    let format = format::of_request(request, RESOURCES)?;
    let status: i64 = status.parse().map_err(|_| not_found("Not Found"))?;
    let problem = Problem {
        title: &format!("Error {status}"),
        detail: status_text(status).ok_or_else(|| not_found("Not Found"))?,
        status,
        kind: "about:blank",
    };
    answer::problem(request, format, &problem)
}
