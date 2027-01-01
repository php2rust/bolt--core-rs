//! Port of `src/Controller`: what makes the pages. The routes name the
//! controllers by their PHP names.

use std::sync::Arc;

use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value, ops, php_array};
use symfony_http_foundation::header_bag::ResponseHeaderBag;
use symfony_http_foundation::json_response::JsonResponse;
use symfony_http_foundation::redirect_response::RedirectResponse;
use symfony_http_foundation::request::{Duplicate, Request};
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_foundation::response::Response;
use symfony_http_kernel::controller::{
    Controller, ControllerResult, Parameter, REQUEST_CLASS, ResponseHandle, as_request,
};
use symfony_http_kernel::controller_resolver::{
    Class, ClassKind, ClassRegistry, DeclarationError, Method,
};
use symfony_http_kernel::exception::{HttpArgs, HttpException, Throwable};
use symfony_http_kernel::http_kernel::HttpKernelInterface;
use symfony_security_core::authentication::token::storage::token_storage::TokenStorageInterface;
use symfony_security_core::exception::{Class as ErrorClass, Error as SecurityError};
use symfony_security_core::user::user_interface::user_value;
use symfony_security_csrf::CsrfToken;

use crate::entity::Outcome;
use crate::routing::Target;
use crate::site;
use crate::support::arr;
use crate::support::str::PHP_WHITESPACE;
use crate::templating::{self, RenderError};

mod api;
pub(crate) mod backend;
pub mod error;
pub mod frontend;
mod image;
mod redirect;

pub use backend::{deny_access_unless_granted, services};

/// `FrontendZoneInterface`: the controllers of the public pages.
pub const FRONTEND_ZONE: &str = "Bolt\\Controller\\Frontend\\FrontendZoneInterface";
/// `BackendZoneInterface`: the controllers of the control panel.
pub const BACKEND_ZONE: &str = "Bolt\\Controller\\Backend\\BackendZoneInterface";
/// `AsyncZoneInterface`: the controllers for scripts.
pub const ASYNC_ZONE: &str = "Bolt\\Controller\\Backend\\Async\\AsyncZoneInterface";
/// `ErrorZoneInterface`: the controller of the pages for errors.
pub const ERROR_ZONE: &str = "Bolt\\Controller\\ErrorZoneInterface";

/// What a controller gives.
pub type Page = Result<ResponseHandle, Throwable>;

/// A PHP exception as the kernel takes it.
pub fn throwable(thrown: Thrown) -> Throwable {
    Arc::new(thrown)
}

/// An error of http-foundation as the kernel takes it.
pub(crate) fn foundation(error: symfony_http_foundation::exception::Error) -> Throwable {
    Arc::new(error)
}

/// `NotFoundHttpException`.
pub fn not_found(message: &str) -> Throwable {
    HttpException::not_found(HttpArgs::message(message)).throwable()
}

/// Declares the controllers of Bolt.
pub fn declare(classes: &mut ClassRegistry) -> Result<(), DeclarationError> {
    for zone in [FRONTEND_ZONE, BACKEND_ZONE, ASYNC_ZONE, ERROR_ZONE] {
        classes.declare_class(Class::of_kind(ClassKind::Interface, zone))?;
    }
    frontend::declare(classes)?;
    backend::declare(classes)?;
    image::declare(classes)?;
    redirect::declare(classes)?;
    api::declare(classes)?;
    error::declare(classes)
}

/// A class with one or more actions.
pub fn class(name: &str, zone: Option<&str>, methods: Vec<Method>) -> Class {
    let class = Class::new(name).implements(zone);
    methods.into_iter().fold(class, Class::with_method)
}

/// The arguments that the kernel gives to an action.
#[derive(Clone, Copy, Debug)]
pub struct Arguments<'a>(&'a [Value]);

impl Arguments<'_> {
    /// The first one: the request.
    pub fn request(&self) -> Result<RequestHandle, Throwable> {
        self.0
            .first()
            .and_then(as_request)
            .ok_or_else(|| throwable(Thrown::new("TypeError", "The action has no request", 0)))
    }

    /// The argument at a place, `null` when there is none.
    pub fn value(&self, index: usize) -> &Value {
        self.0.get(index).unwrap_or(&Value::Null)
    }

    /// An argument as a text.
    pub fn text(&self, index: usize) -> String {
        arr::text(self.value(index))
    }

    /// An argument as a text, `None` for `null`.
    pub fn optional_text(&self, index: usize) -> Option<String> {
        let value = self.value(index);
        (!value.is_null()).then(|| arr::text(value))
    }
}

/// A public method that is an action. Its first parameter is the request.
pub fn action(
    name: &str,
    parameters: Vec<Parameter>,
    body: impl Fn(&Arguments<'_>) -> Page + Send + Sync + 'static,
) -> Method {
    let request = Parameter::new("request").typed(REQUEST_CLASS);
    let parameters = std::iter::once(request).chain(parameters);
    let controller = Controller::new(move |arguments| {
        body(&Arguments(arguments)).map(ControllerResult::Response)
    });
    Method::new(name, controller.with_parameters(parameters))
}

/// `$request->get()`: a parameter of the path, of the query or of the form.
pub fn parameter(request: &RequestHandle, name: &str) -> Option<Value> {
    request.with(|request| {
        [
            request.attributes().all(),
            request.query().all(),
            request.request().all(),
        ]
        .into_iter()
        .find_map(|bag| arr::isset(bag, name).cloned())
    })
}

/// `getFromRequest()`: a parameter without unsafe HTML, `None` when it is
/// empty.
fn clean_parameter(request: &RequestHandle, name: &str) -> Outcome<Option<String>> {
    let Some(value) = parameter(request, name) else {
        return Ok(None);
    };
    let text = ops::to_string(&value)?;
    let text = site::current()?.sanitise(&text.to_string_lossy());
    let text = text.trim_matches(PHP_WHITESPACE);
    Ok((!matches!(text, "" | "0")).then(|| text.to_owned()))
}

/// The number of the page in a list.
fn page_number(request: &RequestHandle) -> Outcome<i64> {
    let page = clean_parameter(request, "page")?;
    Ok(page.map_or(1, |page| ops::to_int(&page.into())))
}

/// `addFlash()`: a message for the next page.
pub fn add_flash(request: &RequestHandle, kind: &str, message: &str) -> Result<(), Throwable> {
    let session = request.with_mut(Request::get_session).map_err(foundation)?;
    let Some(messages) = session.as_flash_bag_aware() else {
        return Ok(());
    };
    messages
        .get_flash_bag()
        .and_then(|messages| messages.add(kind, message.into()))
        .map_err(foundation)
}

/// `$flashBag->set()`: a message in the place of those of the same kind.
fn set_flash(request: &RequestHandle, kind: &str, message: &str) -> Result<(), Throwable> {
    let session = request.with_mut(Request::get_session).map_err(foundation)?;
    let Some(messages) = session.as_flash_bag_aware() else {
        return Ok(());
    };
    messages
        .get_flash_bag()
        .and_then(|messages| messages.set(kind, message.into()))
        .map_err(foundation)
}

/// `CsrfTrait::validateCsrf()`: refuses a request without the token of the
/// session.
pub fn validate_csrf(request: &RequestHandle, id: &str) -> Result<(), Throwable> {
    let token = parameter(request, "_csrf_token").or_else(|| parameter(request, "token"));
    let token = CsrfToken::new(id, token.as_ref().map(arr::text).as_deref());
    let services = site::current().and_then(|site| site.services());
    let services = services.map_err(throwable)?;
    let is_valid = services.csrf().is_token_valid(&token);
    if is_valid.map_err(|error| Arc::new(error) as Throwable)? {
        return Ok(());
    }
    let error = SecurityError::new(ErrorClass::InvalidCsrfToken, "");
    Err(Arc::new(error))
}

/// `$request->setLocale()`.
pub fn set_locale(request: &RequestHandle, locale: &str) -> Outcome<()> {
    request.with_mut(|request| request.set_locale(locale));
    site::set_locale(locale)
}

/// `TwigAwareController::render()`: a page made with the first template that
/// the site has.
pub fn render(templates: &[String], mut parameters: PhpArray) -> Page {
    render_template(templates, &mut parameters).map_err(|error| throwable(error.into()))
}

fn render_template(
    templates: &[String],
    parameters: &mut PhpArray,
) -> Result<ResponseHandle, RenderError> {
    let other = RenderError::Other;
    let site = site::current().map_err(other)?;
    let services = site.services().map_err(other)?;
    if arr::isset(parameters, "user").is_none() {
        let token = services.tokens().get_token();
        let user = token.ok().flatten().and_then(|token| token.get_user());
        parameters.insert("user", user.map_or(Value::Null, |user| user_value(&user)));
    }
    if let Some(theme) = site.config().get("theme") {
        parameters.insert("theme", crate::support::collection::wrap(theme));
    }
    let page = templating::render(templates, parameters.clone())?;
    let response = response(page, 200)
        .map_err(|error| other(symfony_http_kernel::exception::to_thrown(&*error)))?;
    Ok(response)
}

/// `AbstractController::render()` of Symfony: the template gets only these parameters.
pub fn render_only(template: &str, parameters: PhpArray) -> Page {
    let page = templating::render(&[template.to_owned()], parameters);
    response(page.map_err(|error| throwable(error.into()))?, 200)
}

/// `new Response()`.
pub fn response(content: Vec<u8>, status: i64) -> Page {
    let headers = ResponseHeaderBag::new([("", ""); 0]).map_err(foundation)?;
    let response = Response::new(Some(content), status, headers).map_err(foundation)?;
    Ok(ResponseHandle::new(response))
}

/// `new JsonResponse()`.
pub fn json(data: impl Into<Value>, status: i64) -> Page {
    let response = JsonResponse::new(data.into(), status, [("", ""); 0], false);
    let response = response.map_err(|error| Arc::new(error) as Throwable)?;
    Ok(ResponseHandle::new(response.into()))
}

/// The answer to a script that has an error.
fn json_error(message: &str, status: i64) -> Page {
    let error = php_array!["message" => message];
    json(php_array!["error" => error], status)
}

/// The answer to a script without the token of the session.
fn refused_token() -> Page {
    json_error("Invalid CSRF token", 403)
}

/// `generateUrl()`.
pub fn url(name: &str, parameters: PhpArray) -> Result<String, Throwable> {
    let services = site::current().and_then(|site| site.services());
    services
        .map_err(throwable)?
        .urls()
        .generate(name, parameters, Target::Path)
        .map_err(|error| Arc::new(error) as Throwable)
}

/// `redirectToRoute()`.
pub fn redirect_to_route(name: &str, parameters: PhpArray) -> Page {
    let url = url(name, parameters)?;
    let redirect = RedirectResponse::new(url, 302, [("", ""); 0]).map_err(foundation)?;
    Ok(ResponseHandle::new(redirect.into()))
}

/// `forward()`: lets another action make the page.
pub fn forward(request: &RequestHandle, controller: &str, mut path: PhpArray) -> Page {
    path.insert("_controller", controller.into());
    let services = site::current().and_then(|site| site.services());
    let kernel = services
        .map_err(throwable)?
        .kernel()
        .ok_or_else(|| throwable(Thrown::new("LogicException", "There is no kernel", 0)))?;
    let duplicate = request.with_mut(|request| {
        request.duplicate(Duplicate {
            query: Some(PhpArray::new()),
            attributes: Some(path),
            ..Duplicate::default()
        })
    });
    let request = RequestHandle::new(duplicate.map_err(foundation)?);
    kernel.handle(&request, <dyn HttpKernelInterface>::SUB_REQUEST, true)
}
