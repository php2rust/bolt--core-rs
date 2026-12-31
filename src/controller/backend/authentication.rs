//! Port of `src/Controller/Backend/AuthenticationController.php`.

use std::sync::Arc;

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value};
use symfony_form::form_view::own_view_object;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_kernel::controller_resolver::Class;
use symfony_http_kernel::exception::Throwable;
use symfony_security_http::authentication::authentication_utils::AuthenticationUtils;

use crate::controller::backend::services;
use crate::controller::{BACKEND_ZONE, Page, action, class as class_of};
use crate::controller::{redirect_to_route, render, throwable};
use crate::form::login::LoginType;
use crate::form::{handled, is_accepted, refused};
use crate::template_chooser;

pub(super) fn class() -> Class {
    let login = action("login", Vec::new(), |arguments| {
        login(&arguments.request()?)
    });
    let logout = action("logout", Vec::new(), |_| {
        let message = "This should never be reached!";
        Err(throwable(Thrown::new("Exception", message, 0)))
    });
    class_of(
        "Bolt\\Controller\\Backend\\AuthenticationController",
        Some(BACKEND_ZONE),
        vec![login, logout],
    )
}

fn login(request: &RequestHandle) -> Page {
    let services = services()?;
    let is_signed_in = services.user().is_some()
        && services
            .is_granted("IS_AUTHENTICATED_FULLY", &Value::Null)
            .map_err(throwable)?;
    if is_signed_in {
        return redirect_to_route("bolt_dashboard", PhpArray::new());
    }
    let form = handled(&services, request, LoginType::CLASS, Value::Null)?;
    if is_accepted(&form)? {
        return redirect_to_route("bolt_dashboard", PhpArray::new());
    }
    let error = AuthenticationUtils::new(services.requests().clone())
        .get_last_authentication_error(true)
        .map_err(|error| Arc::new(error) as Throwable)?;
    let templates = template_chooser::for_login().map_err(throwable)?;
    let view = form.create_view(None).map_err(|error| refused(&error))?;
    let parameters = php_array![
        "error" => error.unwrap_or_default(),
        "loginForm" => own_view_object(&view),
    ];
    render(&templates, parameters)
}
