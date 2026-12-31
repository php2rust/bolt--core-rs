//! The answers of the API with their headers, also those for errors:
//! `HttpResponseHeadersTrait`, `AddHeadersProcessor` and the error listener of
//! API Platform.

use php2rs_compatibility_tools::hash::{Output, hash};
use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::json::{
    self, JSON_HEX_AMP, JSON_HEX_APOS, JSON_HEX_QUOT, JSON_HEX_TAG, JSON_INVALID_UTF8_IGNORE,
    JSON_PRESERVE_ZERO_FRACTION, JSON_UNESCAPED_UNICODE,
};
use php2rs_compatibility_tools::value::{PhpArray, PhpString, Thrown, Value};
use symfony_http_foundation::header_bag::ResponseHeaderBag;
use symfony_http_foundation::request::Request;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_foundation::response::Response;
use symfony_http_kernel::controller::ResponseHandle;
use symfony_http_kernel::event::ExceptionEvent;
use symfony_http_kernel::exception::{HttpException, Throwable};

use crate::api::format::{self, Format, JSON, JSON_LD};
use crate::api::{PREFIX, Resource};
use crate::controller::{foundation, throwable};
use crate::entity::Outcome;

/// The type of the answers for errors.
const PROBLEM: &str = "application/problem+json";
/// The link that each error in Hydra has.
const HYDRA_ERROR: &str =
    "<http://www.w3.org/ns/hydra/error>; rel=\"http://www.w3.org/ns/json-ld#error\"";

/// A part of the address of a request. The router has refused a request with a
/// wrong one.
pub(super) fn lossy<E>(part: Result<PhpString, E>) -> String {
    part.map_or_else(
        |_| String::new(),
        |part| part.to_string_lossy().into_owned(),
    )
}

/// The address of the documentation, with the name of the site.
pub fn documentation(request: &RequestHandle) -> String {
    let site = request.with_mut(Request::get_scheme_and_http_host);
    let base = request.with_mut(Request::get_base_url);
    let (site, base) = (lossy(site), lossy(base));
    format!("{site}{base}{PREFIX}/docs.jsonld")
}

/// The link to the documentation, for the header `Link`.
pub fn documentation_link(request: &RequestHandle) -> String {
    format!(
        "<{}>; rel=\"http://www.w3.org/ns/hydra/core#apiDocumentation\"",
        documentation(request)
    )
}

/// The text of a document. The formats that are not only JSON have no signs
/// that HTML knows.
fn encode(document: &Value, is_plain: bool) -> Outcome<Vec<u8>> {
    let flags = if is_plain {
        JSON_PRESERVE_ZERO_FRACTION
    } else {
        JSON_HEX_TAG
            | JSON_HEX_APOS
            | JSON_HEX_AMP
            | JSON_HEX_QUOT
            | JSON_UNESCAPED_UNICODE
            | JSON_INVALID_UTF8_IGNORE
    };
    json::encode(document, flags, 512)
        .ok()
        .and_then(|encoded| encoded.json)
        .map(Into::into)
        .ok_or_else(|| Thrown::new("JsonException", "The document has no JSON", 0))
}

/// What an answer has other than its document.
#[derive(Debug, Default)]
pub struct Headers {
    /// `Allow`.
    pub allow: Option<&'static str>,
    /// `Content-Location`, for a request that is not `GET`.
    pub location: Option<String>,
}

impl Headers {
    /// The headers for a list or for one thing.
    pub fn of_resource(
        request: &RequestHandle,
        format: Format,
        address: &str,
        allow: &'static str,
    ) -> Self {
        let method = request.with_mut(Request::get_method);
        let query = request.with_mut(|request| request.server().get("QUERY_STRING", Value::Null));
        let query = crate::support::arr::text(&query);
        let location = (lossy(method) != "GET").then(|| {
            let separator = if query.is_empty() { "" } else { "?" };
            format!("{address}.{}{separator}{query}", format.name)
        });
        Self {
            allow: Some(allow),
            location,
        }
    }
}

fn respond(
    content: Vec<u8>,
    status: i64,
    headers: &[(&str, String)],
) -> Result<ResponseHandle, Throwable> {
    let headers = headers.iter().map(|(name, value)| (*name, value.as_str()));
    let headers = ResponseHeaderBag::new(headers.collect::<Vec<_>>()).map_err(foundation)?;
    let response = Response::new(Some(content), status, headers).map_err(foundation)?;
    Ok(ResponseHandle::new(response))
}

/// An answer with JSON and no other headers.
pub(super) fn plain_json(content: Vec<u8>) -> Result<ResponseHandle, Throwable> {
    respond(content, 200, &[("Content-Type", JSON.types[0].to_owned())])
}

/// The headers that all answers have.
fn common(media_type: &str, link: String) -> Vec<(&'static str, String)> {
    vec![
        ("Vary", "Accept".to_owned()),
        ("X-Content-Type-Options", "nosniff".to_owned()),
        ("X-Frame-Options", "deny".to_owned()),
        ("Content-Type", format!("{media_type}; charset=utf-8")),
        ("Link", link),
    ]
}

/// The tag of a text, for the header `ETag`.
pub fn tag(content: &[u8]) -> Result<String, Throwable> {
    let hash = hash(b"xxh3", content, Output::Hex).map_err(throwable)?;
    Ok(format!("\"{hash}\""))
}

/// An answer with a text that is ready.
pub fn text(
    request: &RequestHandle,
    media_type: &str,
    content: Vec<u8>,
    more: Headers,
) -> Result<ResponseHandle, Throwable> {
    let mut headers = common(media_type, documentation_link(request));
    headers.push(("ETag", tag(&content)?));
    if let Some(allow) = more.allow {
        headers.push(("Allow", allow.to_owned()));
    }
    if let Some(location) = more.location {
        headers.push(("Content-Location", location));
    }
    respond(content, 200, &headers)
}

/// An answer with a document.
pub fn document(
    request: &RequestHandle,
    format: Format,
    document: &Value,
    more: Headers,
) -> Result<ResponseHandle, Throwable> {
    let is_plain = format == JSON;
    let content = encode(document, is_plain).map_err(throwable)?;
    text(request, format.types[0], content, more)
}

/// An answer without a document, after a thing is deleted.
pub fn empty(request: &RequestHandle, allow: &'static str) -> Result<ResponseHandle, Throwable> {
    let mut headers = common("", documentation_link(request));
    headers.retain(|(name, _)| *name != "Content-Type");
    headers.push(("Allow", allow.to_owned()));
    respond(Vec::new(), 204, &headers)
}

/// What an error document says.
#[derive(Debug)]
pub struct Problem<'a> {
    pub title: &'a str,
    pub detail: &'a str,
    pub status: i64,
    pub kind: &'a str,
}

impl Problem<'_> {
    /// The document in the format of RFC 7807.
    pub fn plain(&self) -> PhpArray {
        php_array![
            "title" => self.title,
            "detail" => self.detail,
            "status" => self.status,
            "type" => self.kind,
        ]
    }

    /// The document with the words of Hydra.
    pub fn hydra(&self) -> PhpArray {
        php_array![
            "@context" => format!("{PREFIX}/contexts/Error"),
            "@id" => format!("{PREFIX}/errors/{}", self.status),
            "@type" => "hydra:Error",
            "detail" => self.detail,
            "status" => self.status,
            "type" => self.kind,
            "hydra:description" => self.detail,
            "hydra:title" => self.title,
        ]
    }

    /// The document of JSON:API.
    pub fn json_api(&self) -> PhpArray {
        let error = php_array![
            "id" => format!("{PREFIX}/errors/{}", self.status),
            "title" => self.title,
            "detail" => self.detail,
            "status" => self.status,
            "type" => self.kind,
            "links" => php_array!["type" => self.kind],
            "code" => self.status.to_string(),
        ];
        php_array!["errors" => PhpArray::list([error.into()])]
    }
}

/// Whether the errors of a request are for the API to tell.
fn is_for_api(request: &RequestHandle) -> bool {
    let responds = request.with(|request| request.attributes().get("_api_respond", Value::Null));
    responds.is_truthy() || Resource::of_request(request).is_some()
}

/// The answer for an error.
fn of_error(request: &RequestHandle, error: &Throwable) -> Result<ResponseHandle, Throwable> {
    let http = error.downcast_ref::<HttpException>();
    let (status, detail) = http.map_or_else(
        || (500, "Internal Server Error".to_owned()),
        |error| {
            let message = error.get_message().to_string_lossy().into_owned();
            (error.get_status_code(), message)
        },
    );
    let problem = Problem {
        title: "An error occurred",
        detail: &detail,
        status,
        kind: &format!("/errors/{status}"),
    };
    let link = documentation_link(request);
    let is_in_hydra = format::is_error_in_hydra(request);
    let (document, link) = if is_in_hydra {
        (problem.hydra(), format!("{HYDRA_ERROR},{link}"))
    } else {
        (problem.plain(), link)
    };
    let content = encode(&document.into(), !is_in_hydra).map_err(throwable)?;
    respond(content, status, &common(PROBLEM, link))
}

/// Gives the answer for an error, before the page for errors.
pub fn on_error(event: &mut ExceptionEvent) -> Result<(), Throwable> {
    if event.has_response() || !is_for_api(event.get_request()) {
        return Ok(());
    }
    let response = of_error(event.get_request(), event.get_throwable())?;
    event.set_response(response);
    Ok(())
}

/// An answer that shows an error, for `/api/errors/404`.
pub fn problem(
    request: &RequestHandle,
    format: Format,
    problem: &Problem<'_>,
) -> Result<ResponseHandle, Throwable> {
    let document = if format == JSON {
        problem.plain()
    } else if format == JSON_LD {
        problem.hydra()
    } else {
        problem.json_api()
    };
    let content = encode(&document.into(), format == JSON).map_err(throwable)?;
    let media_type = if format == JSON {
        PROBLEM
    } else {
        format.types[0]
    };
    let response = text(request, media_type, content, Headers::default())?;
    if format == JSON_LD {
        let link = format!("{HYDRA_ERROR},{}", documentation_link(request));
        let set = response.with_mut(|response| response.headers_mut().set(b"Link", &*link, true));
        set.map_err(foundation)?;
    }
    Ok(response)
}
