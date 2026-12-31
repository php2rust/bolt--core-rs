//! Port of `src/Controller/ErrorController.php`: the pages for errors, which
//! the site sets with `notfound`, `forbidden`, `maintenance` and
//! `internal_server_error`.

use std::sync::Arc;

use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value};
use symfony_error_handler::error_renderer::html_error_renderer::{Debug, HtmlErrorRenderer};
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_kernel::controller::Parameter;
use symfony_http_kernel::controller_resolver::{ClassRegistry, DeclarationError};
use symfony_http_kernel::error_controller::ErrorController;
use symfony_http_kernel::exception::{HttpException, Throwable, attribute_status};
use symfony_http_kernel::throwable_object::throwable_of;
use twig::runtime::Context;

use crate::controller::{
    ERROR_ZONE, Page, action, class, frontend, redirect_to_route, render_template, response,
    set_flash, throwable,
};
use crate::services::Services;
use crate::site;
use crate::support::arr;
use crate::templating::{self, RenderError};
use crate::widget::{ZONE, Zone};

/// The class of the controller.
pub const CLASS: &str = "Bolt\\Controller\\ErrorController";

pub(super) fn declare(classes: &mut ClassRegistry) -> Result<(), DeclarationError> {
    let show = action(
        "showAction",
        vec![Parameter::new("exception").typed("Throwable")],
        |arguments| {
            let exception = arguments.value(1);
            let throwable = throwable_of(exception)
                .ok_or_else(|| throwable(Thrown::new("TypeError", "No exception was given", 0)))?;
            show(&arguments.request()?, exception, &throwable)
        },
    );
    classes.declare_class(class(CLASS, Some(ERROR_ZONE), vec![show]))
}

/// The status code of an exception.
fn status_of(exception: &Throwable) -> i64 {
    exception
        .downcast_ref::<HttpException>()
        .map(HttpException::get_status_code)
        .or_else(|| attribute_status(&**exception))
        .unwrap_or(500)
}

/// `showAction()`.
fn show(own: &RequestHandle, exception: &Value, throwable: &Throwable) -> Page {
    if let Some(environment) = templating::get() {
        // PHP goes on without the variable too.
        let _ = environment.add_global("exception", exception.clone());
    }
    let site = site::current().map_err(super::throwable)?;
    let services = site.services().map_err(super::throwable)?;
    let requests = services.requests();
    let request = requests.get_parent_request().unwrap_or_else(|| own.clone());
    let status = status_of(throwable);
    let is_closed = matches!(status, 403 | 404) && site.config().is_on("general/maintenance_mode");
    let (setting, message) = match status {
        503 => ("maintenance", "503: Maintenance mode"),
        _ if is_closed => ("maintenance", "503: Maintenance mode"),
        404 => ("notfound", "404: Not found"),
        403 => ("forbidden", "403: Forbidden"),
        500 if site.config().is_on("general/internal_server_error") => {
            ("internal_server_error", "500: Internal Server Error")
        }
        _ => return default_page(throwable),
    };
    if setting == "forbidden" && may_see_dashboard(&services, &request)? {
        let message = "You do not have permission to access this page.";
        set_flash(&request, "danger", message)?;
        return redirect_to_route("bolt_dashboard", PhpArray::new());
    }
    let pages = site.config().get(&format!("general/{setting}"));
    for page in pages.as_ref().map_or_default(arr::cast).values() {
        if let Some(page) = attempt(&request, &arr::text(page))? {
            return Ok(page);
        }
    }
    let text = format!("{message} (and there was no proper page configured to display)");
    response(text.into_bytes(), 200)
}

/// Whether an error of the control panel is for a user who can go back to the
/// dashboard.
fn may_see_dashboard(services: &Services, request: &RequestHandle) -> Result<bool, Throwable> {
    let zone = request.with(|request| request.attributes().get(ZONE, Value::Null));
    if arr::text(&zone) != Zone::Backend.name() {
        return Ok(false);
    }
    services
        .is_granted("dashboard", &Value::Null)
        .map_err(super::throwable)
}

/// `attemptToRender()`: a record such as `page/not-found`, or a template.
fn attempt(
    request: &RequestHandle,
    item: &str,
) -> Result<Option<symfony_http_kernel::controller::ResponseHandle>, Throwable> {
    let mut parts = item.split('/');
    let content_type = parts.next().unwrap_or_default();
    let slug = parts.next().unwrap_or_default();
    if !matches!(content_type, "" | "0") && !matches!(slug, "" | "0") {
        match frontend::record(request, slug, content_type, false, None) {
            Ok(page) => return Ok(Some(page)),
            Err(error) if status_of(&error) == 404 => {}
            Err(error) => return Err(error),
        }
    }
    match render_template(&[item.to_owned()], &mut Context::new()) {
        Ok(page) => Ok(Some(page)),
        Err(RenderError::NotFound(_)) => Ok(None),
        Err(error) => Err(throwable(error.into())),
    }
}

/// The page of Symfony for an error.
fn default_page(exception: &Throwable) -> Page {
    let services = site::current().and_then(|site| site.services());
    let Some(kernel) = services.map_err(throwable)?.kernel() else {
        return Err(Arc::clone(exception));
    };
    let renderer = Arc::new(HtmlErrorRenderer::new(Debug::Bool(false)));
    ErrorController::new(kernel, Value::Null, renderer)
        .invoke(exception)
        .map(symfony_http_kernel::controller::ResponseHandle::new)
}
