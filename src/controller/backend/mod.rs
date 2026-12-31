//! Port of `src/Controller/Backend`: the pages of the control panel.

use std::sync::Arc;

use php2rs_compatibility_tools::value::{PhpArray, Value};
use symfony_http_kernel::controller_resolver::{ClassRegistry, DeclarationError};
use symfony_http_kernel::exception::Throwable;
use symfony_security_core::exception::Error as SecurityError;

use crate::controller::{Page, render, throwable};
use crate::services::Services;
use crate::site;

mod asynchronous;
mod authentication;
mod bulk;
pub(super) mod content_edit;
mod extensions;
mod files;
mod general;
mod listing;
mod media;
mod reset_password;
mod translation;
mod user;

/// Declares the controllers.
pub(super) fn declare(classes: &mut ClassRegistry) -> Result<(), DeclarationError> {
    let single = [
        authentication::class(),
        bulk::class(),
        media::class(),
        reset_password::class(),
        translation::class(),
    ]
    .into_iter();
    let all = single.chain(content_edit::classes());
    let all = all.chain(listing::classes()).chain(user::classes());
    let all = all.chain(files::classes()).chain(asynchronous::classes());
    let all = all.chain(general::classes()).chain([extensions::class()]);
    for class in all {
        classes.declare_class(class)?;
    }
    Ok(())
}

/// The services of the request.
pub(super) fn services() -> Result<Arc<Services>, Throwable> {
    site::current()
        .and_then(|site| site.services())
        .map_err(throwable)
}

/// `denyAccessUnlessGranted()`.
pub(super) fn deny_access_unless_granted(
    attribute: &str,
    subject: &Value,
) -> Result<(), Throwable> {
    if services()?
        .is_granted(attribute, subject)
        .map_err(throwable)?
    {
        return Ok(());
    }
    Err(Arc::new(SecurityError::access_denied("Access Denied.")))
}

/// `render()` with the name of one template of Bolt.
fn page(template: &str, parameters: PhpArray) -> Page {
    render(&[template.to_owned()], parameters)
}
