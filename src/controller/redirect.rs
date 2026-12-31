//! `RedirectController` of Symfony, for the paths with one `/` too many or too
//! few at the end.

use std::sync::Arc;

use php2rs_compatibility_tools::value::{Value, ops};
use symfony_http_kernel::controller::{Parameter, ResponseHandle};
use symfony_http_kernel::controller_resolver::{ClassRegistry, DeclarationError};
use symfony_http_kernel::exception::Throwable;
use symfony_routing::controller::redirect_controller::RedirectController;

use crate::controller::{action, class};

const CLASS: &str = "Symfony\\Component\\Routing\\Controller\\RedirectController";

pub(super) fn declare(classes: &mut ClassRegistry) -> Result<(), DeclarationError> {
    let parameters = ["path", "permanent", "scheme", "httpPort", "httpsPort"]
        .map(|name| Parameter::new(name).nullable().with_default(Value::Null));
    let redirect = action("urlRedirectAction", parameters.into(), |arguments| {
        let port = |index| {
            let port = arguments.value(index);
            (!port.is_null()).then(|| ops::to_int(port))
        };
        let response = RedirectController::default().url_redirect_action(
            &arguments.request()?,
            &arguments.text(1),
            arguments.value(2).is_truthy(),
            arguments.optional_text(3).as_deref(),
            port(4),
            port(5),
            false,
        );
        let response = response.map_err(|error| Arc::new(error) as Throwable)?;
        Ok(ResponseHandle::new(response.into()))
    });
    classes.declare_class(class(CLASS, None, vec![redirect]))
}
